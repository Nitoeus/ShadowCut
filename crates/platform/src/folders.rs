use std::path::PathBuf;

use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{
    FOLDERID_LocalAppData, FOLDERID_RoamingAppData, FOLDERID_Videos, KF_FLAG_DEFAULT,
    SHGetKnownFolderPath,
};
use windows::core::GUID;

use crate::profile::app_name;

/// The user's videos folder, even if it was moved to another drive.
pub fn videos_folder() -> PathBuf {
    known_folder(&FOLDERID_Videos)
}

/// Settings that follow the user.
pub fn app_data_folder() -> PathBuf {
    known_folder(&FOLDERID_RoamingAppData).join(app_name())
}

/// Large or temporary data that stays on this computer.
pub fn local_data_folder() -> PathBuf {
    known_folder(&FOLDERID_LocalAppData).join(app_name())
}

/// Falls back to the temporary folder, which always exists.
fn known_folder(id: &GUID) -> PathBuf {
    let Ok(path) = (unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None) }) else {
        return std::env::temp_dir();
    };
    // SAFETY: Windows returned a valid string that the caller must free.
    let folder = unsafe { path.to_string() };
    unsafe { CoTaskMemFree(Some(path.as_ptr().cast())) };
    folder.map_or_else(|_| std::env::temp_dir(), PathBuf::from)
}
