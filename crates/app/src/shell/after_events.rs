//! Runs something once the window library is done with the current event.

use std::cell::RefCell;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

/// Tells this subclass apart from others of the same window.
const SUBCLASS: usize = 2;
/// Far from the first ones, which others may use.
const RUN: u32 = WM_APP + 0x1C07;

type Action = Box<dyn FnOnce()>;

thread_local! {
    static WAITING: RefCell<Vec<Action>> = const { RefCell::new(Vec::new()) };
}

/// Windows then has the thread for itself, as it needs for a drag that lasts
/// until the user lets go. Within an event, nothing of the window would move.
pub fn after_events(window: HWND, action: impl FnOnce() + 'static) {
    WAITING.with_borrow_mut(|waiting| waiting.push(Box::new(action)));
    unsafe {
        // Doing this again changes nothing.
        let _ = SetWindowSubclass(window, Some(handle), SUBCLASS, 0);
        // Fails only when the window is gone.
        let _ = PostMessageW(Some(window), RUN, WPARAM(0), LPARAM(0));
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
    if message != RUN {
        return unsafe { DefSubclassProc(window, message, wparam, lparam) };
    }
    // One of them may add another.
    for action in WAITING.take() {
        action();
    }
    LRESULT(0)
}
