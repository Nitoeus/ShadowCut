use std::time::Duration;

use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};

/// The clock that Windows uses to stamp video frames and audio samples.
pub fn time_since_boot() -> Duration {
    let (mut ticks, mut per_second) = (0i64, 0i64);
    // Neither call can fail on any Windows version since XP.
    let _ = unsafe { QueryPerformanceFrequency(&mut per_second) };
    let _ = unsafe { QueryPerformanceCounter(&mut ticks) };
    let nanos = i128::from(ticks) * 1_000_000_000 / i128::from(per_second.max(1));
    Duration::from_nanos(nanos as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_at_real_speed() {
        let before = time_since_boot();
        std::thread::sleep(Duration::from_millis(20));
        let elapsed = time_since_boot() - before;
        assert!(elapsed >= Duration::from_millis(19) && elapsed < Duration::from_millis(500));
    }
}
