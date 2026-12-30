use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use shadowcut_audio::{CHANNELS, Mixer, SAMPLE_RATE, TrackMixer, frame_at};
use shadowcut_media::{AudioEncoder, AudioFormat, TrackFormat};
use shadowcut_platform::time_since_boot;

use crate::error::{EngineError, Result};
use crate::gap::was_asleep;
use crate::outputs::Outputs;
use crate::router::{Router, TrackSource};
use crate::routing::AppFilter;

pub(crate) const TRACK_BITRATE: u64 = 192_000;
/// How often finished sound is encoded.
const ENCODE_INTERVAL: Duration = Duration::from_millis(100);
/// Sound arrives in batches, so the newest part of a track is still incomplete.
const SETTLE_TIME: Duration = Duration::from_millis(300);
/// After this time, everything that was played has been encoded.
pub(crate) const LONGEST_DELAY: Duration = Duration::from_millis(500);

/// Quieter samples cannot be heard.
const AUDIBLE: f32 = 0.001;

/// Where each track was last heard, as positions on it.
type Heard = Arc<Vec<AtomicI64>>;

/// One audio track of the recording.
#[derive(Clone, Debug)]
pub struct AudioTrack {
    pub name: String,
    pub source: TrackSource,
}

/// Tracks and encoders, before any sound is recorded.
pub(crate) struct PreparedAudio {
    tracks: Vec<(AudioTrack, AudioEncoder)>,
    /// Comes first and contains all others, because most players only play the
    /// first track. A single track needs none.
    mix: Option<(String, AudioEncoder)>,
}

pub(crate) struct AudioPipeline {
    router: Router,
    stop: Sender<Duration>,
    encoding: JoinHandle<Result<()>>,
    heard: Heard,
}

/// How many tracks a file with these sounds has.
pub(crate) fn track_count(sounds: usize) -> usize {
    if sounds > 1 { sounds + 1 } else { sounds }
}

impl PreparedAudio {
    pub fn new(tracks: &[AudioTrack], mix_name: &str) -> Result<Self> {
        let format = AudioFormat {
            sample_rate: SAMPLE_RATE,
            channels: CHANNELS,
            bitrate: TRACK_BITRATE,
        };
        let mix = (track_count(tracks.len()) > tracks.len())
            .then(|| AudioEncoder::new(&format))
            .transpose()?
            .map(|encoder| (mix_name.to_owned(), encoder));
        let tracks = tracks
            .iter()
            .map(|track| Ok((track.clone(), AudioEncoder::new(&format)?)))
            .collect::<Result<_>>()?;
        Ok(Self { tracks, mix })
    }

    pub fn formats(&self) -> Result<Vec<TrackFormat>> {
        let mix = self.mix.iter();
        let mix = mix.map(|(name, encoder)| Ok(encoder.format(name)?.as_mix()));
        let tracks = self.tracks.iter();
        mix.chain(tracks.map(|(track, encoder)| Ok(encoder.format(&track.name)?)))
            .collect()
    }

    /// Starts recording sound, except that of the apps in `left_out`. The first
    /// track gets the number `first_track`.
    pub fn start(
        self,
        left_out: Vec<AppFilter>,
        start: Duration,
        first_track: usize,
        outputs: &Outputs,
    ) -> AudioPipeline {
        let sources: Vec<_> = self.tracks.iter().map(|(track, _)| track.clone()).collect();
        let encodings = self.into_encodings(first_track);
        let heard = Arc::clone(&encodings.heard);
        let mixers = encodings.tracks.iter().map(|(mixer, _)| Arc::clone(mixer));
        let routed = sources.into_iter().zip(mixers).collect();
        let router = Router::start(routed, left_out, start, outputs.clone());
        let (stop, stopped) = mpsc::channel();
        let outputs = outputs.clone();
        let encoding =
            std::thread::spawn(move || encode_tracks(encodings, start, &stopped, &outputs));
        AudioPipeline {
            router,
            stop,
            encoding,
            heard,
        }
    }

    fn into_encodings(self, first_track: usize) -> Encodings {
        let mut numbers = first_track..;
        let mut number = |encoder| Encoding {
            encoder,
            track: numbers.next().unwrap_or(first_track),
        };
        let mix = self.mix.map(|(_, encoder)| number(encoder));
        let tracks: Vec<_> = self
            .tracks
            .into_iter()
            .map(|(_, encoder)| (Arc::default(), number(encoder)))
            .collect();
        Encodings {
            samples: vec![Vec::new(); tracks.len()],
            heard: Arc::new(tracks.iter().map(|_| AtomicI64::new(-1)).collect()),
            tracks,
            mix,
            sum: Mixer::new(),
            mixed: Vec::new(),
            encoded: 0,
        }
    }
}
impl AudioPipeline {
    pub fn is_running(&self) -> bool {
        !self.encoding.is_finished()
    }

    /// Whether a sound was heard since a time that counts from the start.
    pub fn was_heard(&self, track: usize, since: Duration) -> bool {
        let since = frame_at(since, Duration::ZERO);
        let heard = self.heard.get(track);
        heard.is_some_and(|heard| heard.load(Ordering::Relaxed) > since)
    }

    /// Records sound up to `end`.
    pub fn stop(self, end: Duration) -> Result<()> {
        // The encoding thread waits for the last sound to arrive. It only goes
        // away earlier when it failed, and joining it reports that.
        let _ = self.stop.send(end);
        let result = self.encoding.join();
        drop(self.router);
        result.map_err(|_| EngineError::ThreadCrashed("audio"))?
    }
}

/// One track of the file.
struct Encoding {
    encoder: AudioEncoder,
    track: usize,
}

impl Encoding {
    fn encode(&mut self, samples: &[f32], outputs: &Outputs) -> shadowcut_media::Result<()> {
        let track = self.track;
        self.encoder
            .encode(samples, |packet| outputs.write(track, packet))
    }

    fn finish(&mut self, outputs: &Outputs) -> shadowcut_media::Result<()> {
        let track = self.track;
        self.encoder.finish(|packet| outputs.write(track, packet))
    }
}

struct Encodings {
    tracks: Vec<(Arc<Mutex<TrackMixer>>, Encoding)>,
    /// What was just recorded of each track.
    samples: Vec<Vec<f32>>,
    heard: Heard,
    mix: Option<Encoding>,
    sum: Mixer,
    mixed: Vec<f32>,
    /// The position up to which all tracks are encoded.
    encoded: i64,
}

impl Encodings {
    /// Fails if the computer slept in the meantime, which ends the session.
    fn encode_until(&mut self, end: i64, outputs: &Outputs) -> Result<()> {
        if was_asleep(self.encoded, end, SAMPLE_RATE.into()) {
            return Err(EngineError::Asleep);
        }
        self.encoded = self.encoded.max(end);
        let tracks = self.tracks.iter_mut().zip(&mut self.samples);
        for (((mixer, encoding), samples), heard) in tracks.zip(self.heard.iter()) {
            samples.clear();
            mixer
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take_until(end, samples);
            if samples.iter().any(|sample| sample.abs() > AUDIBLE) {
                heard.store(end, Ordering::Relaxed);
            }
            encoding.encode(samples, outputs)?;
        }
        if let Some(mix) = &mut self.mix {
            self.sum.mix(&self.samples, &mut self.mixed);
            mix.encode(&self.mixed, outputs)?;
        }
        Ok(())
    }

    fn finish(&mut self, outputs: &Outputs) -> Result<()> {
        let tracks = self.tracks.iter_mut().map(|(_, encoding)| encoding);
        for encoding in tracks.chain(&mut self.mix) {
            encoding.finish(outputs)?;
        }
        Ok(())
    }
}

fn encode_tracks(
    mut encodings: Encodings,
    start: Duration,
    stopped: &Receiver<Duration>,
    outputs: &Outputs,
) -> Result<()> {
    let end = loop {
        match stopped.recv_timeout(ENCODE_INTERVAL) {
            Err(RecvTimeoutError::Timeout) => {
                let settled = time_since_boot().saturating_sub(SETTLE_TIME);
                encodings.encode_until(frame_at(settled, start), outputs)?;
            }
            Ok(end) => break end,
            // The session is gone without stopping, so nobody wants the rest.
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        }
    };
    std::thread::sleep((end + SETTLE_TIME).saturating_sub(time_since_boot()));
    encodings.encode_until(frame_at(end, start), outputs)?;
    encodings.finish(outputs)
}

#[cfg(test)]
mod tests {
    use shadowcut_media::{AudioDecoder, MediaReader};

    use super::*;
    use crate::replay::{ReplayBuffer, ReplaySettings};
    use crate::ring::ReplayStorage;

    const SECOND: i64 = SAMPLE_RATE as i64;
    /// The frequencies of two sounds, and how loud they are.
    const TONES: [(f64, f64); 2] = [(440.0, 0.25), (1000.0, 0.5)];

    fn tone((frequency, volume): (f64, f64)) -> Vec<f32> {
        let step = frequency * std::f64::consts::TAU / f64::from(SAMPLE_RATE);
        (0..2 * SECOND)
            .flat_map(|frame| [((frame as f64 * step).sin() * volume) as f32; 2])
            .collect()
    }

    /// How loud a frequency is.
    fn volume_of(stereo: &[f32], frequency: f64) -> f64 {
        let step = frequency * std::f64::consts::TAU / f64::from(SAMPLE_RATE);
        let (mut re, mut im) = (0.0, 0.0);
        for (index, frame) in stereo.as_chunks::<2>().0.iter().enumerate() {
            let angle = index as f64 * step;
            re += f64::from(frame[0]) * angle.cos();
            im += f64::from(frame[0]) * angle.sin();
        }
        2.0 * re.hypot(im) / (stereo.len() / 2) as f64
    }

    /// One second from the middle of a track.
    fn decoded(path: &std::path::Path, track: usize) -> Vec<f32> {
        let mut reader = MediaReader::open(path).unwrap();
        let mut decoder = AudioDecoder::new(&reader.format(track).unwrap()).unwrap();
        let mut samples = Vec::new();
        while let Some(read) = reader.read().unwrap() {
            if read == track {
                decoder
                    .decode(&reader, |_, new| samples.extend_from_slice(new))
                    .unwrap();
            }
        }
        samples[SECOND as usize..3 * SECOND as usize].to_vec()
    }

    #[test]
    fn a_single_sound_needs_no_mix() {
        assert_eq!([0, 1, 2, 5].map(track_count), [0, 1, 3, 6]);
    }

    #[test]
    fn never_fills_the_time_asleep_with_silence() {
        let sound = AudioTrack {
            name: "Game".to_owned(),
            source: TrackSource::Processes(Vec::new()),
        };
        let audio = PreparedAudio::new(&[sound], "").unwrap();
        let outputs = Outputs::new(audio.formats().unwrap(), None);
        let mut encodings = audio.into_encodings(0);
        // Sound from before the start has nothing to encode.
        encodings.encode_until(-SECOND, &outputs).unwrap();
        encodings.encode_until(SECOND, &outputs).unwrap();
        let after_waking = encodings.encode_until(3600 * SECOND, &outputs);
        assert!(matches!(after_waking, Err(EngineError::Asleep)));
        assert_eq!(encodings.samples[0].len() as i64, 2 * SECOND);
    }

    #[test]
    fn the_first_track_contains_all_sounds() {
        let sounds = ["Game", "Chat"].map(|name| AudioTrack {
            name: name.to_owned(),
            source: TrackSource::Processes(Vec::new()),
        });
        let audio = PreparedAudio::new(&sounds, "All").unwrap();
        // Silence takes the place of the picture, which needs a graphics card.
        let mut picture = Encoding {
            encoder: PreparedAudio::new(&sounds[..1], "")
                .unwrap()
                .tracks
                .remove(0)
                .1,
            track: 0,
        };
        let mut formats = vec![picture.encoder.format("Picture").unwrap()];
        formats.extend(audio.formats().unwrap());
        assert_eq!(formats.len(), 4);
        let replay = ReplaySettings {
            length: Duration::from_secs(5),
            storage: ReplayStorage::Memory,
        };
        let replay = ReplayBuffer::new(&replay, TRACK_BITRATE * 4).unwrap();
        let outputs = Outputs::new(formats, Some(replay));

        let mut encodings = audio.into_encodings(1);
        for ((mixer, _), sound) in encodings.tracks.iter().zip(TONES) {
            mixer.lock().unwrap().add(0, &tone(sound));
        }
        for end in (0..=2 * SECOND).step_by(4800) {
            picture.encode(&[0.0; 9600], &outputs).unwrap();
            encodings.encode_until(end, &outputs).unwrap();
        }
        let heard = encodings.heard.iter();
        let heard: Vec<_> = heard.map(|end| end.load(Ordering::Relaxed)).collect();
        assert_eq!(heard, [2 * SECOND; 2]);
        let path = std::env::temp_dir().join(format!("shadowcut-mix-{}.mp4", std::process::id()));
        let end = Duration::from_millis(1900);
        outputs.save_replay(&path, end, end).unwrap();

        let separate = MediaReader::open(&path).unwrap().separate_sounds();
        // The one instead of the picture is not marked either.
        assert_eq!(separate, [0, 2, 3]);
        let levels = [1, 2, 3].map(|track| {
            let samples = decoded(&path, track);
            TONES.map(|(frequency, _)| volume_of(&samples, frequency))
        });
        std::fs::remove_file(&path).unwrap();
        for (level, wanted) in levels.iter().zip([[0.25, 0.5], [0.25, 0.0], [0.0, 0.5]]) {
            for (level, wanted) in level.iter().zip(wanted) {
                assert!((level - wanted).abs() < 0.02, "{levels:?}");
            }
        }
    }
}
