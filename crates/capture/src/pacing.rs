use std::time::Duration;

/// Asks Windows for every frame it composes.
pub(crate) const EVERY_FRAME: Duration = Duration::ZERO;

/// How long Windows should wait between two frames of a monitor that it composes
/// `refresh_hz` times per second.
///
/// When the target rate divides the refresh rate, Windows can skip the frames
/// nobody needs, which saves GPU time. Otherwise every refresh is needed to pick
/// the frame closest to each slot.
pub(crate) fn min_update_interval(refresh_hz: u32, fps: u32) -> Duration {
    if fps == 0 || !refresh_hz.is_multiple_of(fps) {
        return EVERY_FRAME;
    }
    // Slightly early, so timer jitter does not push a frame to the next refresh.
    (Duration::from_secs(1) / fps).mul_f64(0.75)
}

/// Assigns frames to the slots of a constant frame rate.
#[derive(Debug)]
pub struct FramePacer {
    fps: u32,
    start: Duration,
    last_slot: Option<u64>,
}

impl FramePacer {
    /// `start` is the time of slot 0, on the clock of the frame timestamps.
    pub fn new(fps: u32, start: Duration) -> Self {
        Self {
            fps,
            start,
            last_slot: None,
        }
    }

    /// Returns the slot for a frame, or `None` when its slot is already taken.
    pub fn slot(&mut self, timestamp: Duration) -> Option<u64> {
        let elapsed = timestamp.saturating_sub(self.start);
        let slot = (elapsed.as_secs_f64() * f64::from(self.fps)).round() as u64;
        if self.last_slot.is_some_and(|last| slot <= last) {
            return None;
        }
        self.last_slot = Some(slot);
        Some(slot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kept_slots(refresh_hz: u32, fps: u32, seconds: u32) -> Vec<u64> {
        let mut pacer = FramePacer::new(fps, Duration::ZERO);
        (0..refresh_hz * seconds)
            .filter_map(|i| {
                pacer.slot(Duration::from_secs_f64(
                    f64::from(i) / f64::from(refresh_hz),
                ))
            })
            .collect()
    }

    #[test]
    fn fills_every_slot_when_rates_match() {
        assert_eq!(kept_slots(240, 240, 2), (0..480).collect::<Vec<_>>());
    }

    #[test]
    fn fills_every_slot_when_the_rate_does_not_divide_the_refresh() {
        let slots = kept_slots(240, 144, 1);
        assert_eq!(slots, (0..slots.len() as u64).collect::<Vec<_>>());
        assert!(slots.len() >= 144);
    }

    #[test]
    fn drops_a_second_frame_in_the_same_slot() {
        let mut pacer = FramePacer::new(60, Duration::from_millis(100));
        assert_eq!(pacer.slot(Duration::from_millis(100)), Some(0));
        assert_eq!(pacer.slot(Duration::from_millis(104)), None);
        assert_eq!(pacer.slot(Duration::from_millis(117)), Some(1));
    }

    #[test]
    fn throttles_only_when_the_rate_divides_the_refresh() {
        assert_eq!(min_update_interval(240, 144), EVERY_FRAME);
        let refresh = Duration::from_secs(1) / 240;
        let interval = min_update_interval(240, 120);
        assert!(interval > refresh && interval < refresh * 2);
    }
}
