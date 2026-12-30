use std::collections::VecDeque;
use std::time::Duration;

use crate::format::{CHANNELS, SAMPLE_RATE};

const STEREO: usize = CHANNELS as usize;

/// Timestamps this close to the expected position count as continuous sound.
const JITTER_FRAMES: i64 = SAMPLE_RATE as i64 / 50;
/// Sound is only further ahead than this after the computer slept. Room for all
/// that time would need more than a gigabyte per hour.
const LONGEST_LEAD: i64 = SAMPLE_RATE as i64 * 30;

/// Converts a time to a position on a track that starts at `start`.
/// Sound from before the start gets a negative position.
pub fn frame_at(time: Duration, start: Duration) -> i64 {
    let frames = |span: Duration| (span.as_secs_f64() * f64::from(SAMPLE_RATE)).round() as i64;
    if time >= start {
        frames(time - start)
    } else {
        -frames(start - time)
    }
}

/// Finds the track position of each chunk from one source.
///
/// Chunk timestamps wobble by a few samples. Following them exactly would leave
/// tiny gaps that sound like clicks, so chunks are joined unless they drift far.
#[derive(Debug)]
pub struct SourceClock {
    start: Duration,
    next: Option<i64>,
}

impl SourceClock {
    pub fn new(start: Duration) -> Self {
        Self { start, next: None }
    }

    /// Returns `None` for sound that cannot be placed in time yet.
    pub fn place(&mut self, timestamp: Option<Duration>, frames: usize) -> Option<i64> {
        let measured = timestamp.map(|time| frame_at(time, self.start));
        let position = match (measured, self.next) {
            (Some(measured), Some(next)) if (measured - next).abs() > JITTER_FRAMES => measured,
            (_, Some(next)) => next,
            (measured, None) => measured?,
        };
        self.next = Some(position + frames as i64);
        Some(position)
    }
}

/// Combines any number of sources into one gapless stereo track.
#[derive(Debug, Default)]
pub struct TrackMixer {
    pending: VecDeque<f32>,
    /// Position of the first pending frame.
    base: i64,
}

impl TrackMixer {
    /// Adds sound at a position. Parts that were already taken are dropped, and
    /// so is sound from long after the last part that was taken.
    pub fn add(&mut self, position: i64, samples: &[f32]) {
        if position - self.base > LONGEST_LEAD {
            return;
        }
        let late = usize::try_from(self.base - position).unwrap_or(0) * STEREO;
        let Some(samples) = samples.get(late..).filter(|rest| !rest.is_empty()) else {
            return;
        };
        let offset = usize::try_from(position - self.base).unwrap_or(0) * STEREO;
        let end = offset + samples.len();
        if self.pending.len() < end {
            self.pending.resize(end, 0.0);
        }
        for (mixed, sample) in self.pending.range_mut(offset..end).zip(samples) {
            *mixed += sample;
        }
    }

    /// Moves everything before `end` to `out`, with silence where nothing played.
    pub fn take_until(&mut self, end: i64, out: &mut Vec<f32>) {
        let wanted = usize::try_from(end - self.base).unwrap_or(0) * STEREO;
        let available = wanted.min(self.pending.len());
        out.extend(
            self.pending
                .drain(..available)
                .map(|sample| sample.clamp(-1.0, 1.0)),
        );
        out.resize(out.len() + wanted - available, 0.0);
        self.base = self.base.max(end);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: Duration = Duration::from_secs(100);

    fn taken(mixer: &mut TrackMixer, end: i64) -> Vec<f32> {
        let mut out = Vec::new();
        mixer.take_until(end, &mut out);
        out
    }

    #[test]
    fn converts_times_on_both_sides_of_the_start() {
        assert_eq!(frame_at(START + Duration::from_millis(10), START), 480);
        assert_eq!(frame_at(START - Duration::from_millis(10), START), -480);
    }

    #[test]
    fn joins_chunks_despite_timestamp_jitter() {
        let mut clock = SourceClock::new(START);
        assert_eq!(clock.place(Some(START), 480), Some(0));
        let jittery = START + Duration::from_micros(10_100);
        assert_eq!(clock.place(Some(jittery), 480), Some(480));
        assert_eq!(clock.place(None, 480), Some(960));
    }

    #[test]
    fn keeps_real_pauses() {
        let mut clock = SourceClock::new(START);
        clock.place(Some(START), 480);
        let later = START + Duration::from_secs(1);
        assert_eq!(clock.place(Some(later), 480), Some(48_000));
    }

    #[test]
    fn waits_for_a_first_timestamp() {
        assert_eq!(SourceClock::new(START).place(None, 480), None);
    }

    #[test]
    fn sums_overlapping_sources_and_fills_gaps() {
        let mut mixer = TrackMixer::default();
        mixer.add(1, &[0.25; 4]);
        mixer.add(2, &[0.5; 2]);
        let expected = [0.0, 0.0, 0.25, 0.25, 0.75, 0.75, 0.0, 0.0];
        assert_eq!(taken(&mut mixer, 4), expected);
    }

    #[test]
    fn drops_sound_that_arrives_too_late() {
        let mut mixer = TrackMixer::default();
        taken(&mut mixer, 2);
        mixer.add(0, &[0.1, 0.1, 0.2, 0.2, 0.3, 0.3]);
        assert_eq!(taken(&mut mixer, 3), [0.3, 0.3]);
        mixer.add(0, &[0.9; 2]);
        assert_eq!(taken(&mut mixer, 4), [0.0, 0.0]);
    }

    #[test]
    fn makes_no_room_for_the_time_asleep() {
        let mut mixer = TrackMixer::default();
        let hour = 3600 * i64::from(SAMPLE_RATE);
        mixer.add(hour, &[0.5; 2]);
        assert!(mixer.pending.is_empty());
        // Sound that waits because the computer is busy is kept.
        mixer.add(10 * i64::from(SAMPLE_RATE), &[0.5; 2]);
        assert!(!mixer.pending.is_empty());
    }

    #[test]
    fn limits_loud_mixes() {
        let mut mixer = TrackMixer::default();
        mixer.add(0, &[0.9, -0.9]);
        mixer.add(0, &[0.9, -0.9]);
        assert_eq!(taken(&mut mixer, 1), [1.0, -1.0]);
    }
}
