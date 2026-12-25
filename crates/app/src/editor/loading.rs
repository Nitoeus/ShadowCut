//! Reads what the timeline shows, without holding up the window.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use shadowcut_editor::{Footage, read_peaks, read_thumbnails};
use slint::{Rgb8Pixel, SharedPixelBuffer};

use super::in_session;

type Pixels = SharedPixelBuffer<Rgb8Pixel>;

/// How often a waveform grows on the screen while it is read.
const PEAKS_INTERVAL: Duration = Duration::from_millis(300);

/// Counts requests. Only the latest one continues.
#[derive(Default)]
pub struct Requests(Arc<AtomicU64>);

impl Requests {
    fn next(&self) -> impl Fn() -> bool + Send + 'static + use<> {
        let latest = Arc::clone(&self.0);
        let number = latest.fetch_add(1, Ordering::Relaxed) + 1;
        move || latest.load(Ordering::Relaxed) == number
    }

    fn cancel(&self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
}

impl Drop for Requests {
    fn drop(&mut self) {
        self.cancel();
    }
}

/// Reads the waveforms of all sounds. A missing waveform is no reason for a
/// message, because the player reports files it cannot read.
pub fn waveforms(id: u64, footage: Footage, requests: &Requests) {
    let is_wanted = requests.next();
    std::thread::spawn(move || {
        let mut last_shown = Instant::now();
        let peaks = read_peaks(&footage, |known| {
            if last_shown.elapsed() >= PEAKS_INTERVAL {
                last_shown = Instant::now();
                let known = known.to_vec();
                in_session(id, |app, session| session.show_peaks(app, known));
            }
            is_wanted()
        });
        if let Ok(peaks) = peaks {
            in_session(id, |app, session| session.show_peaks(app, peaks));
        }
    });
}

/// Reads a small picture for each of these times. `show` receives them with their
/// time, on another thread.
pub fn thumbnails(
    footage: Footage,
    times: Vec<i64>,
    height: u32,
    requests: &Requests,
    show: impl Fn(i64, Pixels) + Send + 'static,
) {
    let is_wanted = requests.next();
    std::thread::spawn(move || {
        // Reported by the player as well.
        let _ = read_thumbnails(&footage, &times, height, |index, picture| {
            if !is_wanted() {
                return false;
            }
            let pixels = Pixels::clone_from_slice(
                picture.pixels.as_flattened(),
                picture.width,
                picture.height,
            );
            show(times[index], pixels);
            true
        });
    });
}
