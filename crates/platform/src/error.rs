use thiserror::Error;

/// A failed Windows call, described by what the app was trying to do.
#[derive(Debug, Error)]
#[error("could not {action}: {source}")]
pub struct WindowsError {
    pub action: &'static str,
    pub source: windows::core::Error,
}

/// Names the failed action, so an error reads as a sentence.
pub trait During<T> {
    fn during(self, action: &'static str) -> Result<T, WindowsError>;
}

impl<T> During<T> for windows::core::Result<T> {
    fn during(self, action: &'static str) -> Result<T, WindowsError> {
        self.map_err(|source| WindowsError { action, source })
    }
}
