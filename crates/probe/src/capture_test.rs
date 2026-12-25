use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use anyhow::Result;
use shadowcut_capture::{CaptureOptions, CaptureSession, Display, FramePacer, GpuDevice};

use shadowcut_platform::time_since_boot;

use crate::pattern;
use crate::usage::UsageMeter;

/// Time for the pattern window and capture to settle before counting.
const WARM_UP: Duration = Duration::from_secs(1);

#[derive(Default)]
struct Counts {
    delivered: u64,
    kept: u64,
    first_slot: Option<u64>,
    last_slot: u64,
    last_timestamp: Option<Duration>,
    /// How often each gap between two frames occurred, in half milliseconds.
    gaps: BTreeMap<u128, u32>,
}

/// Captures an animated window and reports how many frame slots stayed empty.
pub fn run(display_index: u32, display: &Display, fps: u32, duration: Duration) -> Result<()> {
    let gpu = GpuDevice::for_display(display)?;
    let _pattern = pattern::spawn(display_index)?;
    std::thread::sleep(WARM_UP);

    let counts = Arc::new(Mutex::new(Counts::default()));
    let options = CaptureOptions {
        min_update_interval: display.min_update_interval(fps),
        show_cursor: true,
        held_frames: 1,
    };
    let mut pacer = FramePacer::new(fps, time_since_boot());
    let shared = Arc::clone(&counts);
    let meter = UsageMeter::start()?;
    let session = CaptureSession::start(&gpu, display, options, move |frame| {
        let mut counts = shared.lock().unwrap_or_else(PoisonError::into_inner);
        counts.delivered += 1;
        if let Some(last) = counts.last_timestamp.replace(frame.timestamp) {
            let gap = frame.timestamp.saturating_sub(last);
            *counts
                .gaps
                .entry(gap.as_micros().div_ceil(500))
                .or_default() += 1;
        }
        if let Some(slot) = pacer.slot(frame.timestamp) {
            counts.kept += 1;
            counts.first_slot.get_or_insert(slot);
            counts.last_slot = slot;
        }
    })?;
    std::thread::sleep(duration);
    let usage = meter.read()?;
    drop(session);

    let counts = counts.lock().unwrap_or_else(PoisonError::into_inner);
    let slots = counts.last_slot + 1 - counts.first_slot.unwrap_or(0);
    let skipped = slots.saturating_sub(counts.kept);
    println!(
        "{fps} FPS on {} Hz: delivered {}, kept {}, skipped {skipped} of {slots} ({:.2}%)",
        display.refresh_hz,
        counts.delivered,
        counts.kept,
        skipped as f64 / slots as f64 * 100.0
    );
    let gaps: Vec<_> = counts
        .gaps
        .iter()
        .filter(|(_, count)| **count > 2)
        .map(|(half_ms, count)| format!("{:.1} ms x{count}", *half_ms as f64 / 2.0))
        .collect();
    println!("Gaps between frames, rounded up: {}", gaps.join(", "));
    println!(
        "CPU {:.2}%, RAM {:.1} MB working set, {:.1} MB private",
        usage.cpu_percent, usage.working_set_mb, usage.private_mb
    );
    Ok(())
}
