//! Closes a running ShadowCut completely. The installer needs its files.

use std::time::{Duration, Instant};

use anyhow::{Result, bail};
use shadowcut_protocol::{ConnectionError, Request, send, service_pipe};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};

use crate::single_instance;

/// What asks for this on the command line.
pub const ARGUMENT: &str = "--quit";
/// A long recording needs a moment to be finished.
const PATIENCE: Duration = Duration::from_secs(60);
const INTERVAL: Duration = Duration::from_millis(100);

/// Returns once the window and the service are gone.
pub fn quit_everything() -> Result<()> {
    let started = Instant::now();
    if let Some(window) = single_instance::window() {
        // Fails only if the window has closed in the meantime.
        let _ = unsafe { PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0)) };
    }
    // Most of the time, no service runs.
    let _ = send(&service_pipe(), &Request::Quit);
    while single_instance::is_open()? || service_runs() {
        if started.elapsed() > PATIENCE {
            bail!("ShadowCut did not close");
        }
        std::thread::sleep(INTERVAL);
    }
    Ok(())
}

fn service_runs() -> bool {
    !matches!(
        send(&service_pipe(), &Request::Status),
        Err(ConnectionError::NotRunning)
    )
}
