const MICROS_PER_SECOND: i64 = 1_000_000;

/// Converts between the ticks of a track and microseconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrackClock {
    ticks_per_second: u32,
}

impl TrackClock {
    pub fn new(ticks_per_second: u32) -> Self {
        Self {
            ticks_per_second: ticks_per_second.max(1),
        }
    }

    pub fn ticks_per_second(self) -> u32 {
        self.ticks_per_second
    }

    /// Converts ticks to microseconds. [`Self::ticks`] never leads back to an
    /// earlier tick: whoever goes on to a picture would otherwise never get there.
    pub fn micros(self, ticks: i64) -> i64 {
        let micros = ticks * MICROS_PER_SECOND / i64::from(self.ticks_per_second);
        // Only happens with more than 500,000 ticks per second.
        if self.ticks(micros) < ticks {
            micros + 1
        } else {
            micros
        }
    }

    /// Converts microseconds to the nearest tick.
    pub fn ticks(self, micros: i64) -> i64 {
        let scaled = micros * i64::from(self.ticks_per_second);
        (scaled + MICROS_PER_SECOND / 2).div_euclid(MICROS_PER_SECOND)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Usual and unusual ones, up to the 100 nanoseconds of Windows.
    const RATES: [u32; 12] = [
        1, 30, 600, 15_360, 48_000, 90_000, 500_000, 500_001, 720_000, 999_999, 1_000_000,
        10_000_000,
    ];

    fn some_ticks(rate: u32) -> impl Iterator<Item = i64> {
        let hour = i64::from(rate) * 3600;
        (0..3000).chain((0..3000).map(move |step| hour + step * 7))
    }

    #[test]
    fn a_picture_is_always_reached() {
        for rate in RATES {
            let clock = TrackClock::new(rate);
            for ticks in some_ticks(rate) {
                let back = clock.ticks(clock.micros(ticks));
                assert!(back >= ticks, "{ticks} at {rate}");
                if rate <= 1_000_000 {
                    assert_eq!(back, ticks, "at {rate}");
                }
            }
        }
    }

    #[test]
    fn usual_rates_are_rounded_down() {
        for rate in RATES.into_iter().filter(|&rate| rate <= 500_000) {
            let clock = TrackClock::new(rate);
            for ticks in some_ticks(rate) {
                assert_eq!(clock.micros(ticks), ticks * 1_000_000 / i64::from(rate));
            }
        }
        assert_eq!(TrackClock::new(15_360).micros(256), 16_666);
        assert_eq!(TrackClock::new(15_360).ticks(-1_000_000), -15_360);
    }
}
