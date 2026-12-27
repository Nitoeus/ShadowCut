use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use shadowcut_audio::{
    AudioApp, AudioSource, AudioStream, CHANNELS, SourceClock, TrackMixer, is_microphone_connected,
    list_audio_apps,
};
use shadowcut_platform::{ComGuard, fullscreen_app, parent_processes};

use crate::audio_pipeline::AudioTrack;
use crate::error::EngineError;
use crate::microphone_gate::{GateFilter, MicrophoneGate};
use crate::outputs::Outputs;
use crate::routing::{AppFilter, AppRules};

/// How soon an app that starts to play sound is noticed.
const SCAN_INTERVAL: Duration = Duration::from_millis(500);
/// Some system processes can never be recorded, so trying again must end.
const MAX_ATTEMPTS: u32 = 3;

/// Where the sound of a track comes from.
#[derive(Clone, Debug)]
pub enum TrackSource {
    /// Apps that may come and go during the recording.
    Apps(AppFilter),
    /// Exactly these processes, whether they play sound yet or not.
    Processes(Vec<u32>),
    Microphone {
        /// Uses the default one of Windows if empty or not connected.
        id: Option<String>,
        gate: MicrophoneGate,
    },
}

type SharedMixer = Arc<Mutex<TrackMixer>>;

/// Connects sound sources to tracks on its own thread until dropped.
pub(crate) struct Router {
    stop: Option<Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl Router {
    pub fn start(
        tracks: Vec<(AudioTrack, SharedMixer)>,
        start: Duration,
        outputs: Outputs,
    ) -> Self {
        let (stop, stopped) = mpsc::channel();
        let connections = Connections::new(tracks, start, outputs);
        Self {
            stop: Some(stop),
            thread: Some(std::thread::spawn(move || connections.run(&stopped))),
        }
    }
}

impl Drop for Router {
    fn drop(&mut self) {
        drop(self.stop.take());
        if let Some(thread) = self.thread.take() {
            // A panic was already reported by the thread itself.
            let _ = thread.join();
        }
    }
}

/// A source that should be recorded for as long as the session runs.
struct Permanent {
    track: usize,
    /// What the user chose. It may not be connected.
    wanted: AudioSource,
    /// What is recorded now.
    source: AudioSource,
    gate: Option<MicrophoneGate>,
    stream: Option<AudioStream>,
    failures: u32,
}

impl Permanent {
    /// Changes between the chosen microphone and the default one when the chosen
    /// one is unplugged or comes back.
    fn follow_connection(&mut self) {
        let source = match &self.wanted {
            AudioSource::Microphone { id: Some(id) } if !is_microphone_connected(id) => {
                AudioSource::Microphone { id: None }
            }
            wanted => wanted.clone(),
        };
        if source != self.source {
            self.source = source;
            self.stream = None;
            self.failures = 0;
        }
    }
}

struct Connections {
    start: Duration,
    outputs: Outputs,
    names: Vec<String>,
    mixers: Vec<SharedMixer>,
    rules: AppRules,
    /// Which processes belong to which track, as long as these apps play.
    plan: HashMap<u32, usize>,
    planned_for: Vec<AudioApp>,
    permanent: Vec<Permanent>,
    /// Recorded apps by process, with their track.
    apps: HashMap<u32, (usize, AudioStream)>,
    failures: HashMap<u32, u32>,
}

impl Connections {
    fn new(tracks: Vec<(AudioTrack, SharedMixer)>, start: Duration, outputs: Outputs) -> Self {
        let mut filters = Vec::new();
        let mut permanent = Vec::new();
        let (mut names, mut mixers) = (Vec::new(), Vec::new());
        for (index, (track, mixer)) in tracks.into_iter().enumerate() {
            let mut add = |source: AudioSource, gate| {
                permanent.push(Permanent {
                    track: index,
                    wanted: source.clone(),
                    source,
                    gate,
                    stream: None,
                    failures: 0,
                });
            };
            match track.source {
                TrackSource::Apps(filter) => filters.push((index, filter)),
                TrackSource::Processes(processes) => {
                    for process_id in processes {
                        add(AudioSource::App { process_id }, None);
                    }
                }
                TrackSource::Microphone { id, gate } => {
                    add(AudioSource::Microphone { id }, Some(gate));
                }
            }
            names.push(track.name);
            mixers.push(mixer);
        }
        Self {
            start,
            outputs,
            names,
            mixers,
            rules: AppRules::new(filters),
            plan: HashMap::new(),
            planned_for: Vec::new(),
            permanent,
            apps: HashMap::new(),
            failures: HashMap::new(),
        }
    }

    fn run(mut self, stopped: &Receiver<()>) {
        let _com = ComGuard::new();
        loop {
            self.connect_permanent();
            if !self.rules.is_empty() {
                self.connect_apps();
            }
            if stopped.recv_timeout(SCAN_INTERVAL) != Err(RecvTimeoutError::Timeout) {
                return;
            }
        }
    }

    /// Opens the microphone, also again after it was unplugged.
    fn connect_permanent(&mut self) {
        for source in &mut self.permanent {
            source.follow_connection();
        }
        let missing: Vec<usize> = (0..self.permanent.len())
            .filter(|&index| {
                let source = &self.permanent[index];
                let runs = source.stream.as_ref().is_some_and(AudioStream::is_running);
                !runs && source.failures < MAX_ATTEMPTS
            })
            .collect();
        for index in missing {
            let Permanent {
                track,
                ref source,
                ref gate,
                ..
            } = self.permanent[index];
            match self.record(source.clone(), track, gate.clone()) {
                Ok(stream) => self.permanent[index].stream = Some(stream),
                Err(error) => {
                    self.permanent[index].failures += 1;
                    if self.permanent[index].failures == MAX_ATTEMPTS {
                        self.report(track, error);
                    }
                }
            }
        }
    }

    fn connect_apps(&mut self) {
        // Fails for a moment while audio devices change. The next scan catches up.
        let Ok(apps) = list_audio_apps() else {
            return;
        };
        let is_new_game = fullscreen_app().is_some_and(|game| self.rules.note_game(&game.name));
        // Listing all processes takes long, and nothing else changes the plan.
        if is_new_game || apps != self.planned_for {
            self.plan = self.rules.plan(&apps, &parent_processes());
            self.planned_for = apps;
        }
        let plan = self.plan.clone();
        self.apps.retain(|process, (track, stream)| {
            plan.get(process) == Some(track) && stream.is_running()
        });
        self.failures
            .retain(|process, _| plan.contains_key(process));
        for (process_id, track) in plan {
            let attempts = self.failures.get(&process_id).copied().unwrap_or(0);
            if self.apps.contains_key(&process_id) || attempts >= MAX_ATTEMPTS {
                continue;
            }
            match self.record(AudioSource::App { process_id }, track, None) {
                Ok(stream) => {
                    self.apps.insert(process_id, (track, stream));
                }
                Err(error) => {
                    self.failures.insert(process_id, attempts + 1);
                    if attempts + 1 == MAX_ATTEMPTS {
                        self.report(track, error);
                    }
                }
            }
        }
    }

    fn report(&self, track: usize, source: shadowcut_audio::AudioError) {
        self.outputs.report(EngineError::AudioSource {
            track: self.names[track].clone(),
            source,
        });
    }

    fn record(
        &self,
        source: AudioSource,
        track: usize,
        gate: Option<MicrophoneGate>,
    ) -> shadowcut_audio::Result<AudioStream> {
        let mixer = Arc::clone(&self.mixers[track]);
        let mut clock = SourceClock::new(self.start);
        let mut filter = gate.map(GateFilter::new);
        let mut filtered = Vec::new();
        AudioStream::start(source, move |chunk| {
            let samples = match &mut filter {
                Some(filter) => {
                    filter.apply(chunk.samples, &mut filtered);
                    &filtered[..]
                }
                None => chunk.samples,
            };
            let frames = samples.len() / usize::from(CHANNELS);
            if let Some(position) = clock.place(chunk.timestamp, frames) {
                mixer
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .add(position, samples);
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_the_default_microphone_while_the_chosen_one_is_missing() {
        let chosen = AudioSource::Microphone {
            id: Some("missing".to_owned()),
        };
        let mut microphone = Permanent {
            track: 0,
            wanted: chosen.clone(),
            source: chosen.clone(),
            gate: None,
            stream: None,
            failures: MAX_ATTEMPTS,
        };
        microphone.follow_connection();
        assert_eq!(microphone.source, AudioSource::Microphone { id: None });
        assert_eq!(microphone.wanted, chosen);
        assert_eq!(microphone.failures, 0);
        // Staying there does not start again from the beginning.
        microphone.failures = 1;
        microphone.follow_connection();
        assert_eq!(microphone.failures, 1);
    }
}
