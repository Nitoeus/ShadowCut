use std::time::Duration;

use anyhow::{Result, ensure};

use crate::impact_test::Workload;
use crate::pattern;
use crate::record_test::RecordTest;
use crate::usage::Leftovers;

const ROUNDS: usize = 6;
const RECORDING: Duration = Duration::from_millis(1500);
/// Windows frees some resources with a short delay.
const SETTLE: Duration = Duration::from_millis(500);
/// Growth that caches and drivers may cause without a leak.
const ALLOWED_VIDEO_MEMORY_MB: f64 = 5.0;
const ALLOWED_THREADS: u32 = 2;

/// Starts and stops `workload` repeatedly and checks that nothing is left behind.
pub fn run(test: &RecordTest, workload: Workload) -> Result<()> {
    let _pattern = pattern::spawn(test.display_index)?;
    let mut history = Vec::new();
    for round in 1..=ROUNDS {
        let running = workload.start(test)?;
        std::thread::sleep(RECORDING);
        running.stop()?;
        std::thread::sleep(SETTLE);
        let left = Leftovers::read(&test.display)?;
        println!(
            "after {round}: {:.0} MB video memory, {} threads, {} handles, {:.1} MB RAM",
            left.video_memory_mb, left.threads, left.handles, left.private_mb
        );
        history.push(left);
    }
    // The first round loads drivers that stay loaded, so compare with the second.
    let (early, late) = (&history[1], &history[ROUNDS - 1]);
    ensure!(
        late.video_memory_mb <= early.video_memory_mb + ALLOWED_VIDEO_MEMORY_MB
            && late.threads <= early.threads + ALLOWED_THREADS,
        "{workload:?} leaves resources behind"
    );
    println!("{workload:?} cleans up after itself");
    Ok(())
}
