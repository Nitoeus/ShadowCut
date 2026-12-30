//! Closes a running ShadowCut completely. The installer needs its files.

use std::time::Duration;

use anyhow::{Result, ensure};
use shadowcut_protocol::{ConnectionError, Request, send, service_pipe};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};

use crate::single_instance;

/// What asks for this on the command line.
pub const ARGUMENT: &str = "--quit";
/// Together a minute. The user may have to decide about an export, and a long
/// recording needs a moment to be finished.
const LOOKS: u32 = 600;
const INTERVAL: Duration = Duration::from_millis(100);

/// Returns once the window and the service are gone. If the window stays open,
/// the service must stay as well.
pub fn quit_everything() -> Result<()> {
    let window = single_instance::window;
    let is_closed = close_window(window, ask_to_close, single_instance::is_open, INTERVAL)?;
    ensure!(is_closed, "the window did not close");
    // Most of the time, no service runs.
    let _ = send(&service_pipe(), &Request::Quit);
    let is_gone = wait_until(|| Ok(!service_runs()), INTERVAL)?;
    ensure!(is_gone, "the service did not quit");
    Ok(())
}

/// Asks the window to close as soon as it exists, and returns whether it did. It
/// is asked only once, because it may pass the question on to the user.
fn close_window<Window>(
    find: impl Fn() -> Option<Window>,
    mut ask: impl FnMut(Window),
    is_open: impl Fn() -> Result<bool>,
    interval: Duration,
) -> Result<bool> {
    let mut is_asked = false;
    let is_closed = || {
        if !is_asked && let Some(window) = find() {
            ask(window);
            is_asked = true;
        }
        Ok(!is_open()?)
    };
    wait_until(is_closed, interval)
}

fn ask_to_close(window: HWND) {
    // Fails only if the window has closed in the meantime.
    let _ = unsafe { PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0)) };
}

fn service_runs() -> bool {
    !matches!(
        send(&service_pipe(), &Request::Status),
        Err(ConnectionError::NotRunning)
    )
}

/// Returns whether it happened in time.
fn wait_until(mut is_done: impl FnMut() -> Result<bool>, interval: Duration) -> Result<bool> {
    for _ in 0..LOOKS {
        if is_done()? {
            return Ok(true);
        }
        std::thread::sleep(interval);
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    const NONE: Duration = Duration::ZERO;

    #[test]
    fn a_window_is_asked_once_even_if_it_appears_late() {
        let (looks, asked) = (Cell::new(0), Cell::new(0));
        let find = || {
            looks.set(looks.get() + 1);
            (looks.get() > 2).then_some(())
        };
        let ask = |()| asked.set(asked.get() + 1);
        // The user keeps it open.
        assert!(!close_window(find, ask, || Ok(true), NONE).unwrap());
        assert_eq!(asked.get(), 1);
    }

    #[test]
    fn goes_on_when_the_window_is_gone() {
        let is_open = Cell::new(true);
        let ask = |()| is_open.set(false);
        assert!(close_window(|| Some(()), ask, || Ok(is_open.get()), NONE).unwrap());
        let nothing = close_window(|| None, |()| {}, || Ok(false), NONE);
        assert!(nothing.unwrap());
    }
}
