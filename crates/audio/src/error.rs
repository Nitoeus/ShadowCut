use shadowcut_platform::WindowsError;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AudioError {
    #[error("Windows did not open the audio stream in time")]
    ActivationTimeout,
    #[error("the audio capture thread stopped unexpectedly")]
    ThreadStopped,
    #[error(transparent)]
    Windows(#[from] WindowsError),
}

pub type Result<T> = std::result::Result<T, AudioError>;
