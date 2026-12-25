use std::path::{Path, PathBuf};

use anyhow::Result;
use shadowcut_platform::ComGuard;
use windows::Win32::Foundation::ERROR_CANCELLED;
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog,
    IShellItem, SHCreateItemFromParsingName, SIGDN_FILESYSPATH,
};
use windows::core::{HSTRING, PCWSTR};

use crate::single_instance;

/// Lets the user choose a folder. Returns `None` if they cancelled.
pub fn pick_folder(current: &Path) -> Result<Option<PathBuf>> {
    let _com = ComGuard::for_shell();
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL)?;
        dialog.SetOptions(FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)?;
        // Starts elsewhere if the current folder does not exist yet.
        let item: windows::core::Result<IShellItem> =
            SHCreateItemFromParsingName(&HSTRING::from(current), None);
        if let Ok(folder) = item {
            dialog.SetFolder(&folder)?;
        }
        ask(&dialog)
    }
}

/// Lets the user choose a file with one of these extensions. `name` describes
/// them. Returns `None` if they cancelled.
pub fn pick_file(name: &str, extensions: &[&str]) -> Result<Option<PathBuf>> {
    let _com = ComGuard::for_shell();
    let patterns: Vec<_> = extensions.iter().map(|e| format!("*.{e}")).collect();
    let (name, patterns) = (HSTRING::from(name), HSTRING::from(patterns.join(";")));
    let types = [COMDLG_FILTERSPEC {
        pszName: PCWSTR(name.as_ptr()),
        pszSpec: PCWSTR(patterns.as_ptr()),
    }];
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL)?;
        dialog.SetOptions(FOS_FILEMUSTEXIST | FOS_FORCEFILESYSTEM)?;
        dialog.SetFileTypes(&types)?;
        ask(&dialog)
    }
}

/// Shows a dialog and returns what was chosen.
unsafe fn ask(dialog: &IFileOpenDialog) -> Result<Option<PathBuf>> {
    unsafe {
        if let Err(error) = dialog.Show(single_instance::window()) {
            return match error.code() == ERROR_CANCELLED.to_hresult() {
                true => Ok(None),
                false => Err(error.into()),
            };
        }
        let name = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = name.to_string();
        CoTaskMemFree(Some(name.as_ptr().cast()));
        Ok(Some(path?.into()))
    }
}
