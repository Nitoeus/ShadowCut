use std::ffi::{CStr, c_int};
use std::path::PathBuf;

use ffmpeg_sys_next as ff;
use shadowcut_platform::{ShaderError, WindowsError};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum MediaError {
    #[error("could not write the video file: {0}")]
    File(#[from] std::io::Error),
    #[error("this graphics card or driver does not offer the {0} encoder")]
    EncoderMissing(&'static str),
    #[error("could not {action}: {reason}")]
    Ffmpeg {
        action: &'static str,
        reason: String,
    },
    #[error("this file contains {0}")]
    Unsupported(&'static str),
    #[error("there is not enough memory to {0}")]
    OutOfMemory(&'static str),
    #[error("the file path {0} contains unsupported characters")]
    InvalidPath(PathBuf),
    #[error(transparent)]
    Shader(#[from] ShaderError),
    #[error(transparent)]
    Windows(#[from] WindowsError),
}

pub type Result<T> = std::result::Result<T, MediaError>;

/// Turns an FFmpeg return code into a result. Negative codes are errors.
pub(crate) fn check(code: c_int, action: &'static str) -> Result<c_int> {
    if code >= 0 {
        return Ok(code);
    }
    let mut text = [0; 256];
    // SAFETY: the buffer is valid for its full length and gets terminated.
    let reason = unsafe {
        ff::av_strerror(code, text.as_mut_ptr(), text.len());
        CStr::from_ptr(text.as_ptr()).to_string_lossy().into_owned()
    };
    Err(MediaError::Ffmpeg { action, reason })
}
