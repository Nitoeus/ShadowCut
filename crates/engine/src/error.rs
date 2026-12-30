use shadowcut_audio::AudioError;
use shadowcut_capture::CaptureError;
use shadowcut_media::MediaError;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum EngineError {
    #[error(transparent)]
    Capture(#[from] CaptureError),
    #[error(transparent)]
    Media(#[from] MediaError),
    #[error("the track '{track}' misses a sound source: {source}")]
    AudioSource { track: String, source: AudioError },
    #[error("the {0} thread stopped unexpectedly")]
    ThreadCrashed(&'static str),
    #[error("the computer was asleep")]
    Asleep,
    #[error("a recording is already running")]
    AlreadyRecording,
    #[error("no recording is running")]
    NotRecording,
    #[error("instant replay is turned off")]
    ReplayOff,
    #[error("instant replay has not captured anything yet")]
    ReplayEmpty,
    #[error("instant replay could not use its storage: {0}")]
    ReplayStorage(#[source] std::io::Error),
}

impl EngineError {
    /// Whether nothing is broken, so a new session will work as soon as the
    /// computer is awake and has a monitor.
    pub fn is_interruption(&self) -> bool {
        matches!(
            self,
            Self::Asleep | Self::Capture(CaptureError::MonitorMissing)
        )
    }
}

pub type Result<T> = std::result::Result<T, EngineError>;
