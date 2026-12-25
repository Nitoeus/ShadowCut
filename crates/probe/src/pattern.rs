use std::time::{Duration, Instant};

use anyhow::Result;
use shadowcut_capture::{Display, GpuDevice};

use crate::helper::{Helper, report_ready};
use crate::window::TestWindow;

/// The window closes by itself after this time, even if the test crashed.
const LONGEST_TEST: Duration = Duration::from_secs(120);

/// Shows a window that changes on every refresh, so capture always has new
/// frames. The color drifts slowly to stay comfortable to look at.
pub fn show(display: &Display) -> Result<()> {
    let gpu = GpuDevice::for_display(display)?;
    let window = TestWindow::open(&gpu, display)?;
    window.show(&gpu, 0.3, true)?;
    report_ready();
    let started = Instant::now();
    while started.elapsed() < LONGEST_TEST {
        let phase = started.elapsed().as_secs_f32() * 2.0;
        window.show(&gpu, 0.3 + 0.1 * phase.sin(), true)?;
    }
    Ok(())
}

/// Shows the window from a separate process until dropped.
pub fn spawn(display_index: u32) -> Result<Helper> {
    Helper::spawn(&["pattern", &display_index.to_string()])
}
