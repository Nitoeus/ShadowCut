use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use anyhow::{Result, ensure};
use shadowcut_audio::{
    AudioSource, AudioStream, CHANNELS, SAMPLE_RATE, SourceClock, TrackMixer, list_audio_apps,
};

use crate::tone::{self, VOLUME, level_db};
use crate::usage::UsageMeter;

const FREQUENCIES: [u32; 2] = [440, 1000];
const RECORDING: Duration = Duration::from_secs(3);
/// Time for the test sounds to start, and spare time after the recording.
const SETTLE: Duration = Duration::from_secs(1);

/// How much quieter a foreign sound must be to count as separated.
const REQUIRED_SEPARATION_DB: f64 = 40.0;

pub fn list_apps() -> Result<()> {
    for app in list_audio_apps()? {
        println!("{:>6}  {}", app.process_id, app.name);
    }
    Ok(())
}

/// Plays two sounds from two processes and checks that each gets its own track.
pub fn check_separation() -> Result<()> {
    let lifetime = RECORDING + SETTLE * 5;
    let players = [
        tone::spawn(FREQUENCIES[0], lifetime)?,
        tone::spawn(FREQUENCIES[1], lifetime)?,
    ];
    std::thread::sleep(SETTLE);

    let meter = UsageMeter::start()?;
    let tracks = players
        .iter()
        .map(|player| {
            // Apps join one by one, which must not disturb the tracks already open.
            std::thread::sleep(SETTLE);
            Track::record(AudioSource::App {
                process_id: player.process_id(),
            })
        })
        .collect::<Result<Vec<_>>>()?;
    std::thread::sleep(RECORDING);
    let usage = meter.read()?;

    let mut separated = true;
    for (index, track) in tracks.iter().enumerate() {
        let samples = track.samples();
        let own = level_db(&samples, FREQUENCIES[index]);
        let foreign = level_db(&samples, FREQUENCIES[1 - index]);
        separated &= own - foreign >= REQUIRED_SEPARATION_DB;
        println!(
            "Track {index}: own sound {own:.1} dB, other sound {foreign:.1} dB, {:.2} s, clicks at {:?} s",
            samples.len() as f64 / f64::from(SAMPLE_RATE) / f64::from(CHANNELS),
            clicks(&samples, FREQUENCIES[index])
        );
    }
    println!(
        "CPU {:.2}%, RAM {:.1} MB working set",
        usage.cpu_percent, usage.working_set_mb
    );
    check_microphone();
    ensure!(separated, "the tracks contain each other's sound");
    println!("Tracks are separate");
    Ok(())
}

/// Counts microphone samples without looking at or keeping them.
fn check_microphone() {
    let received = Arc::new(AtomicU64::new(0));
    let counter = Arc::clone(&received);
    let stream = AudioStream::start(AudioSource::Microphone { id: None }, move |chunk| {
        counter.fetch_add(chunk.samples.len() as u64, Ordering::Relaxed);
    });
    match stream {
        Ok(_stream) => {
            std::thread::sleep(SETTLE);
            let frames = received.load(Ordering::Relaxed) / u64::from(CHANNELS);
            println!("Microphone: {frames} frames in one second");
        }
        Err(error) => println!("Microphone: {error}"),
    }
}

/// Finds clicks: jumps between samples that are steeper than the tone allows.
fn clicks(stereo: &[f32], frequency: u32) -> Vec<f32> {
    let steepest = VOLUME * std::f32::consts::TAU * frequency as f32 / SAMPLE_RATE as f32;
    let left: Vec<f32> = stereo.iter().step_by(2).copied().collect();
    // The first sound after the stream opens is a jump from silence, not a click.
    let opening = left.iter().take_while(|&&sample| sample == 0.0).count();
    left.windows(2)
        .enumerate()
        .skip(opening)
        .filter(|(_, pair)| (pair[1] - pair[0]).abs() > steepest * 1.5)
        .map(|(index, _)| index as f32 / SAMPLE_RATE as f32)
        .collect()
}

struct Track {
    mixer: Arc<Mutex<Placed>>,
    _stream: AudioStream,
}

#[derive(Default)]
struct Placed {
    clock: Option<SourceClock>,
    mixer: TrackMixer,
    end: i64,
}

impl Track {
    fn record(source: AudioSource) -> Result<Self> {
        let mixer = Arc::new(Mutex::new(Placed::default()));
        let shared = Arc::clone(&mixer);
        let stream = AudioStream::start(source, move |chunk| {
            let mut track = shared.lock().unwrap_or_else(PoisonError::into_inner);
            let Some(timestamp) = chunk.timestamp else {
                return;
            };
            let frames = chunk.samples.len() / usize::from(CHANNELS);
            let position = track
                .clock
                .get_or_insert_with(|| SourceClock::new(timestamp))
                .place(Some(timestamp), frames);
            if let Some(position) = position {
                track.mixer.add(position, chunk.samples);
                track.end = position + frames as i64;
            }
        })?;
        Ok(Self {
            mixer,
            _stream: stream,
        })
    }

    fn samples(&self) -> Vec<f32> {
        let mut track = self.mixer.lock().unwrap_or_else(PoisonError::into_inner);
        let end = track.end;
        let mut samples = Vec::new();
        track.mixer.take_until(end, &mut samples);
        samples
    }
}
