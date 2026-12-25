use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use shadowcut_media::{EncodedPacket, TrackFormat};

use crate::error::{EngineError, Result};
use crate::recording_file::RecordingFile;
use crate::replay::ReplayBuffer;

/// Sound is encoded up to this much later than it was played.
const LONGEST_DELAY: Duration = Duration::from_millis(1500);
const DELAY_WITHOUT_SOUND: Duration = Duration::from_millis(300);
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// Sends each encoded packet to the replay buffer, the recording, or both, so
/// using them together costs the game nothing extra.
#[derive(Clone)]
pub(crate) struct Outputs {
    tracks: Arc<Vec<TrackFormat>>,
    state: Arc<Mutex<State>>,
    keyframe_wanted: Arc<AtomicBool>,
}

struct State {
    replay: Option<ReplayBuffer>,
    file: Option<RecordingFile>,
    problems: Vec<EngineError>,
}

impl Outputs {
    pub fn new(tracks: Vec<TrackFormat>, replay: Option<ReplayBuffer>) -> Self {
        Self {
            tracks: Arc::new(tracks),
            state: Arc::new(Mutex::new(State {
                replay,
                file: None,
                problems: Vec::new(),
            })),
            keyframe_wanted: Arc::new(AtomicBool::new(false)),
        }
    }

    /// A full disk ends the affected output but never the session.
    pub fn write(&self, track: usize, packet: &EncodedPacket<'_>) {
        let micros = self.tracks[track].micros(packet.pts);
        let mut state = self.lock();
        if let Some(replay) = &mut state.replay
            && let Err(error) = replay.push(track, micros, packet)
        {
            state.replay = None;
            state.problems.push(EngineError::ReplayStorage(error));
        }
        if let Some(file) = &mut state.file
            && let Err(error) = file.write(track, micros, packet)
        {
            // Dropping the file still completes what was written so far.
            state.file = None;
            state.problems.push(error.into());
        }
    }

    /// Whether the next video frame should allow a recording to start.
    pub fn take_keyframe_request(&self) -> bool {
        self.keyframe_wanted.swap(false, Ordering::Relaxed)
    }

    /// Keeps a problem for the user without stopping the session.
    pub fn report(&self, problem: EngineError) {
        self.lock().problems.push(problem);
    }

    pub fn take_problems(&self) -> Vec<EngineError> {
        std::mem::take(&mut self.lock().problems)
    }

    pub fn is_recording(&self) -> bool {
        self.lock().file.is_some()
    }

    /// The running recording, and where in it a time is, in microseconds.
    pub fn place_in_file(&self, time: Duration) -> Option<(PathBuf, i64)> {
        let state = self.lock();
        let file = state.file.as_ref()?;
        Some((file.path().to_owned(), file.place_of(time)))
    }

    pub fn start_file(&self, path: &Path) -> Result<()> {
        if self.is_recording() {
            return Err(EngineError::AlreadyRecording);
        }
        let file = RecordingFile::create(path, &self.tracks)?;
        self.lock().file = Some(file);
        self.keyframe_wanted.store(true, Ordering::Relaxed);
        Ok(())
    }

    /// Ends the recording at `end`, once the sound up to then has arrived.
    pub fn stop_file(&self, end: Duration) -> Result<PathBuf> {
        let patience = if self.tracks.len() > 1 {
            LONGEST_DELAY
        } else {
            DELAY_WITHOUT_SOUND
        };
        let asked = Instant::now();
        self.lock()
            .file
            .as_mut()
            .ok_or(EngineError::NotRecording)?
            .end_at(end);
        loop {
            let mut state = self.lock();
            let is_complete = state.file.as_ref().is_none_or(|file| {
                self.tracks.len() > 1 && file.is_complete() || asked.elapsed() >= patience
            });
            if is_complete {
                let file = state.file.take().ok_or(EngineError::NotRecording)?;
                // Completing the file takes time, and new packets must not wait.
                drop(state);
                let path = file.path().to_owned();
                file.finish()?;
                return Ok(path);
            }
            drop(state);
            std::thread::sleep(POLL_INTERVAL);
        }
    }

    /// Saves the last `length` before `end` and returns the clip's real length.
    pub fn save_replay(&self, path: &Path, end: Duration, length: Duration) -> Result<Duration> {
        let clip = self
            .lock()
            .replay
            .as_ref()
            .ok_or(EngineError::ReplayOff)?
            .select(end, length)
            .ok_or(EngineError::ReplayEmpty)?;
        clip.save(path, &self.tracks)
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
