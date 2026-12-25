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

pub type Result<T> = std::result::Result<T, EngineError>;
