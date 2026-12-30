use shadowcut_platform::WindowsError;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum CaptureError {
    #[error("this Windows version does not support screen capture")]
    Unsupported,
    #[error("the monitor is not connected")]
    MonitorMissing,
    #[error(transparent)]
    Windows(#[from] WindowsError),
}

pub type Result<T> = std::result::Result<T, CaptureError>;
