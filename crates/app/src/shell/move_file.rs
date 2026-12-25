use std::path::Path;

use anyhow::{Context, Result};
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, ERROR_FILE_EXISTS};
use windows::Win32::Storage::FileSystem::{MOVEFILE_COPY_ALLOWED, MoveFileExW};
use windows::core::HSTRING;

/// Moves a file, but never over another one. `false` if the name is taken.
pub fn move_file(from: &Path, to: &Path) -> Result<bool> {
    let result = unsafe {
        MoveFileExW(
            &HSTRING::from(from),
            &HSTRING::from(to),
            MOVEFILE_COPY_ALLOWED,
        )
    };
    let Err(error) = result else {
        return Ok(true);
    };
    let is_taken = [ERROR_ALREADY_EXISTS, ERROR_FILE_EXISTS]
        .iter()
        .any(|taken| error.code() == taken.to_hresult());
    if is_taken {
        return Ok(false);
    }
    Err(error).with_context(|| format!("could not move {}", from.display()))
}
