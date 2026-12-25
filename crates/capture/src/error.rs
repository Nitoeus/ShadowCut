use shadowcut_platform::WindowsError;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum CaptureError {
    #[error("this Windows version does not support screen capture")]
    Unsupported,
    #[error(transparent)]
    Windows(#[from] WindowsError),
}

pub type Result<T> = std::result::Result<T, CaptureError>;
