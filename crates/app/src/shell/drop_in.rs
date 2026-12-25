//! Receives files that are dropped onto the window.

use std::cell::Cell;
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Ole::RevokeDragDrop;
use windows::Win32::UI::Shell::{
    DefSubclassProc, DragAcceptFiles, DragFinish, DragQueryFileW, HDROP, SetWindowSubclass,
};
use windows::Win32::UI::WindowsAndMessaging::WM_DROPFILES;

/// Tells this subclass apart from others of the same window.
const SUBCLASS: usize = 3;
/// Asks for the number of files instead of a name.
const COUNT: u32 = u32::MAX;

type Receiver = fn(Vec<PathBuf>);

thread_local! {
    static RECEIVER: Cell<Option<Receiver>> = const { Cell::new(None) };
}

/// Calls `receiver` with the files of every drop, while the window handles an
/// event. The thread of the window must call this.
pub fn accept_files(window: HWND, receiver: Receiver) {
    RECEIVER.set(Some(receiver));
    unsafe {
        // The window library takes all drops but does nothing with them. It is
        // no problem if it did not.
        let _ = RevokeDragDrop(window);
        // If this fails, dropping files does nothing.
        let _ = SetWindowSubclass(window, Some(handle), SUBCLASS, 0);
        DragAcceptFiles(window, true);
    }
}

unsafe extern "system" fn handle(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    if message != WM_DROPFILES {
        return unsafe { DefSubclassProc(window, message, wparam, lparam) };
    }
    let drop = HDROP(wparam.0 as *mut _);
    let files = unsafe {
        let files = files_of(drop);
        DragFinish(drop);
        files
    };
    if let Some(receiver) = RECEIVER.get() {
        receiver(files);
    }
    LRESULT(0)
}

/// # Safety
/// `drop` must be valid.
unsafe fn files_of(drop: HDROP) -> Vec<PathBuf> {
    let count = unsafe { DragQueryFileW(drop, COUNT, None) };
    let files = (0..count).map(|index| {
        let length = unsafe { DragQueryFileW(drop, index, None) };
        // With room for the end of the text.
        let mut name = vec![0; length as usize + 1];
        let length = unsafe { DragQueryFileW(drop, index, Some(&mut name)) };
        PathBuf::from(OsString::from_wide(&name[..length as usize]))
    });
    files.collect()
}
