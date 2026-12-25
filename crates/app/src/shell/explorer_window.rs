//! Makes sure that a folder is visible after Explorer was asked to open it.

use std::path::Path;
use std::time::Duration;

use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetForegroundWindow, GetWindowTextW, IsIconic, IsWindowVisible,
    SW_RESTORE, SetForegroundWindow, ShowWindow,
};
use windows::core::BOOL;

use crate::single_instance;

/// How Explorer calls the windows of folders.
const CLASS: &str = "CabinetWClass";
/// Explorer may have to start first.
const TRIES: u32 = 50;
const PAUSE: Duration = Duration::from_millis(100);

/// The windows of folders at one moment.
pub struct ExplorerWindows(Vec<HWND>);

impl ExplorerWindows {
    pub fn now() -> Self {
        Self(folder_windows())
    }

    /// Waits for the window of a folder, which is a new one or shows its name,
    /// and brings it forward if Windows left it behind. `false` if there is none.
    pub fn bring_forward(&self, folder: &Path) -> bool {
        let name = folder.file_name().unwrap_or(folder.as_os_str());
        let name = name.to_string_lossy();
        let ours = single_instance::window();
        for _ in 0..TRIES {
            std::thread::sleep(PAUSE);
            let front = unsafe { GetForegroundWindow() };
            // Explorer came by itself, or a program that replaces it.
            if !front.is_invalid() && Some(front) != ours {
                return true;
            }
            let window = folder_windows()
                .into_iter()
                .find(|window| !self.0.contains(window) || title(*window).starts_with(&*name));
            if let Some(window) = window {
                show(window);
                return true;
            }
        }
        false
    }
}

fn show(window: HWND) {
    unsafe {
        if IsIconic(window).as_bool() {
            // Reports whether the window was visible before, not success.
            let _ = ShowWindow(window, SW_RESTORE);
        }
        // Refused only if the user went on to something else.
        let _ = SetForegroundWindow(window);
    }
}

/// From front to back.
fn folder_windows() -> Vec<HWND> {
    unsafe extern "system" fn collect(window: HWND, list: LPARAM) -> BOOL {
        if unsafe { IsWindowVisible(window) }.as_bool() && class(window) == CLASS {
            // SAFETY: This is the list below, which outlives the call.
            unsafe { &mut *(list.0 as *mut Vec<HWND>) }.push(window);
        }
        true.into()
    }
    let mut windows = Vec::new();
    // Without a desktop there are no windows either.
    let _ = unsafe { EnumWindows(Some(collect), LPARAM(&raw mut windows as isize)) };
    windows
}

fn class(window: HWND) -> String {
    let mut text = [0; 64];
    let length = unsafe { GetClassNameW(window, &mut text) };
    String::from_utf16_lossy(&text[..length as usize])
}

fn title(window: HWND) -> String {
    let mut text = [0; 256];
    let length = unsafe { GetWindowTextW(window, &mut text) };
    String::from_utf16_lossy(&text[..length as usize])
}
