use anyhow::Result;
use shadowcut_platform::app_name;
use windows::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, ERROR_FILE_NOT_FOUND, GetLastError, HANDLE, HWND,
};
use windows::Win32::System::Threading::{CreateMutexW, OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, IsIconic, SW_RESTORE, SetForegroundWindow, ShowWindow,
};
use windows::core::{HSTRING, PCWSTR, w};

/// How the window library calls all of its windows.
const CLASS: PCWSTR = w!("Window Class");

/// Marks this program as the open window until dropped.
pub struct Instance(HANDLE);

impl Drop for Instance {
    fn drop(&mut self) {
        // Windows would close it anyway when the program ends.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// Returns `None` if a window is already open, and brings that one forward.
pub fn acquire() -> Result<Option<Instance>> {
    let mutex = unsafe { CreateMutexW(None, false, &mutex_name()) }?;
    let is_open = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    let instance = Instance(mutex);
    if !is_open {
        return Ok(Some(instance));
    }
    if let Some(window) = window() {
        unsafe {
            if IsIconic(window).as_bool() {
                // Reports whether the window was visible before, not success.
                let _ = ShowWindow(window, SW_RESTORE);
            }
            // Windows refuses this if the user works elsewhere, and blinks.
            let _ = SetForegroundWindow(window);
        }
    }
    Ok(None)
}

/// Whether a window is open, or still closing.
pub fn is_open() -> Result<bool> {
    let name = mutex_name();
    let mutex = unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, &name) };
    match mutex {
        Ok(mutex) => {
            drop(Instance(mutex));
            Ok(true)
        }
        Err(error) if error.code() == ERROR_FILE_NOT_FOUND.to_hresult() => Ok(false),
        Err(error) => Err(error.into()),
    }
}

fn mutex_name() -> HSTRING {
    HSTRING::from(format!("{}.Window", app_name()))
}

/// The open window of this program.
pub fn window() -> Option<HWND> {
    // The title of the window.
    let title = HSTRING::from(app_name());
    unsafe { FindWindowW(CLASS, &title) }.ok()
}
