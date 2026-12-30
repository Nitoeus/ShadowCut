/// Seconds without anything new after which the computer must have been asleep.
/// Everything else that holds up the recording takes much less time.
const LONGEST_GAP: i64 = 10;

/// Whether the computer slept between two times, which count `per_second` steps.
///
/// The clock goes on while it sleeps. Filling that time with silence would need
/// more than a gigabyte of memory per hour.
pub(crate) fn was_asleep(last: i64, next: i64, per_second: i64) -> bool {
    next - last > LONGEST_GAP * per_second
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_long_gaps_are_sleep() {
        let millis = 1000;
        assert!(!was_asleep(5_000, 5_100, millis));
        assert!(!was_asleep(5_000, 15_000, millis));
        assert!(was_asleep(5_000, 15_001, millis));
        assert!(was_asleep(-300, 8 * 3_600_000, millis));
        // The end of a recording may be before the newest sound.
        assert!(!was_asleep(5_000, 4_000, millis));
    }
}
