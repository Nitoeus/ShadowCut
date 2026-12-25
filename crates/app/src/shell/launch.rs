use std::path::Path;

use anyhow::{Context, Result, bail};
use windows::Win32::UI::Shell::{
    ILFree, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, SHOpenFolderAndSelectItems,
    SHParseDisplayName, ShellExecuteExW,
};
use windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow, SW_SHOWNORMAL};
use windows::core::{HSTRING, PCWSTR, w};

use super::explorer_window::ExplorerWindows;
use crate::single_instance;

/// Opens a file or a page with the user's default program.
fn open(path: &Path) -> Result<()> {
    let file = HSTRING::from(path);
    let mut launch = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        // The thread that opens files ends soon. Without the first flag, what
        // Windows still has to do by then would be lost.
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        hwnd: single_instance::window().unwrap_or_default(),
        lpVerb: w!("open"),
        lpFile: PCWSTR(file.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    let_others_come_forward();
    unsafe { ShellExecuteExW(&mut launch) }.with_context(|| path.display().to_string())
}

/// Opens a page in the user's browser.
pub fn open_page(address: &str) -> Result<()> {
    open(Path::new(address))
}

/// Opens a folder in Explorer, in front of this window.
pub fn open_folder(folder: &Path) -> Result<()> {
    let windows = ExplorerWindows::now();
    open(folder)?;
    expect_window(&windows, folder)
}

/// Opens the folder of a file and selects the file.
pub fn show_in_folder(path: &Path) -> Result<()> {
    let windows = ExplorerWindows::now();
    let mut item = std::ptr::null_mut();
    unsafe { SHParseDisplayName(&HSTRING::from(path), None, &mut item, 0, None) }
        .with_context(|| path.display().to_string())?;
    let_others_come_forward();
    let result = unsafe { SHOpenFolderAndSelectItems(item, None, 0) };
    unsafe { ILFree(Some(item)) };
    result?;
    expect_window(&windows, path.parent().unwrap_or(path))
}

/// Windows keeps new windows behind the one in use, unless that one agrees.
fn let_others_come_forward() {
    // Fails if the user already works elsewhere, and then nothing should move.
    let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
}

fn expect_window(windows: &ExplorerWindows, folder: &Path) -> Result<()> {
    if !windows.bring_forward(folder) {
        bail!("Explorer did not show {}", folder.display());
    }
    Ok(())
}
