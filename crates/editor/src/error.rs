use shadowcut_audio::AudioError;
use shadowcut_capture::CaptureError;
use shadowcut_media::MediaError;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum EditorError {
    #[error("this file contains no video")]
    NoVideo,
    #[error("this file contains no sound")]
    NoSound,
    /// Every sound is muted, or there is none.
    #[error("nothing can be heard")]
    Silent,
    #[error("there is no graphics card with a monitor")]
    NoGraphicsCard,
    /// The user stopped it.
    #[error("cancelled")]
    Cancelled,
    #[error("the clip is too long for a file of this size")]
    TooLong,
    #[error("the size of the file cannot be read: {0}")]
    Size(std::io::Error),
    #[error(transparent)]
    Media(#[from] MediaError),
    #[error(transparent)]
    Audio(#[from] AudioError),
    #[error(transparent)]
    Capture(#[from] CaptureError),
}

pub type Result<T> = std::result::Result<T, EditorError>;
