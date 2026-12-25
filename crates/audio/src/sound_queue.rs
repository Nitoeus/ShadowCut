use std::collections::VecDeque;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use crate::format::{CHANNELS, SAMPLE_RATE};

const STEREO: usize = CHANNELS as usize;
/// How much is prepared, so a slow disk is not heard.
const AHEAD: usize = SAMPLE_RATE as usize * STEREO * 150 / 1000;
/// Sound that is cut off crackles, so its last samples become quiet.
const FADE_OUT: usize = SAMPLE_RATE as usize * STEREO * 12 / 1000;

/// Windows drops the last packets when a device stops, so they are silent.
const SILENT_END: usize = SAMPLE_RATE as usize * STEREO * 80 / 1000;

/// Samples on their way from the thread that makes them to the one of the device.
#[derive(Default)]
pub(crate) struct SoundQueue {
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Default)]
struct State {
    /// The end of what was played before the last restart.
    leaving: VecDeque<f32>,
    samples: VecDeque<f32>,
    /// Counts the restarts.
    round: u64,
    is_closed: bool,
    /// How many frames were taken in total.
    taken: u64,
    /// The value of `taken` when this round began to play.
    began_at: Option<u64>,
}

impl SoundQueue {
    /// Forgets what still waits and asks for new samples.
    pub fn restart(&self) {
        let mut state = self.lock();
        state.leave();
        state.round += 1;
        state.began_at = None;
        self.changed.notify_all();
    }

    /// Ends the sound softly. No more samples are asked for.
    pub fn close(&self) {
        let mut state = self.lock();
        if state.is_closed {
            return;
        }
        state.leave();
        state.leaving.extend([0.0; SILENT_END]);
        state.is_closed = true;
        self.changed.notify_all();
    }

    pub fn is_closed(&self) -> bool {
        self.lock().is_closed
    }

    /// Waits until samples are needed. Returns the round they are for, or `None`
    /// once the queue is closed.
    pub fn wait_for_room(&self) -> Option<u64> {
        let state = self
            .changed
            .wait_while(self.lock(), |state| {
                !state.is_closed && state.samples.len() >= AHEAD
            })
            .unwrap_or_else(PoisonError::into_inner);
        (!state.is_closed).then_some(state.round)
    }

    /// Adds samples, unless a restart made them useless.
    pub fn push(&self, round: u64, samples: &[f32]) {
        let mut state = self.lock();
        if state.round == round && !state.is_closed {
            state.samples.extend(samples);
            self.changed.notify_all();
        }
    }

    /// Waits a moment for the first samples.
    pub fn wait_for_start(&self, patience: Duration) {
        let waiting = self
            .changed
            .wait_timeout_while(self.lock(), patience, |state| {
                !state.is_closed && state.samples.len() < AHEAD / 2
            });
        drop(waiting);
    }

    /// How many frames can be taken, at most `most`.
    pub fn available(&self, most: usize) -> usize {
        let state = self.lock();
        most.min((state.leaving.len() + state.samples.len()) / STEREO)
    }

    /// Fills `target`, which must not be longer than what is available.
    pub fn take(&self, target: &mut [f32]) {
        let mut state = self.lock();
        let old = state.leaving.len().min(target.len());
        let (leaving, new) = target.split_at_mut(old);
        move_samples(&mut state.leaving, leaving);
        if !new.is_empty() && state.began_at.is_none() {
            state.began_at = Some(state.taken + (old / STEREO) as u64);
        }
        move_samples(&mut state.samples, new);
        state.taken += (target.len() / STEREO) as u64;
        self.changed.notify_all();
    }

    /// The frame of the device where this round began, once that is known.
    pub fn began_at(&self) -> Option<u64> {
        self.lock().began_at
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl State {
    /// Keeps only a short end, which becomes quiet.
    fn leave(&mut self) {
        let mut samples = std::mem::take(&mut self.samples);
        samples.truncate(FADE_OUT);
        // Without new samples since the last time, that end is still there.
        if samples.is_empty() {
            return;
        }
        let frames = (samples.len() / STEREO) as f32;
        for (index, sample) in samples.iter_mut().enumerate() {
            *sample *= 1.0 - ((index / STEREO) as f32 + 1.0) / frames;
        }
        self.leaving.append(&mut samples);
    }
}

/// Samples that are missing in spite of [`SoundQueue::available`] become silent.
fn move_samples(from: &mut VecDeque<f32>, to: &mut [f32]) {
    for target in to {
        *target = from.pop_front().unwrap_or(0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn take(queue: &SoundQueue, frames: usize) -> Vec<f32> {
        let mut samples = vec![9.0; queue.available(frames) * STEREO];
        queue.take(&mut samples);
        samples
    }

    #[test]
    fn a_restart_fades_out_and_drops_the_rest() {
        let queue = SoundQueue::default();
        let round = queue.wait_for_room().unwrap();
        queue.push(round, &vec![1.0; AHEAD]);
        assert_eq!(take(&queue, 100), vec![1.0; 200]);
        assert_eq!(queue.began_at(), Some(0));

        queue.restart();
        assert_eq!(queue.began_at(), None);
        queue.push(round, &[7.0; 20]);
        let next = queue.wait_for_room().unwrap();
        queue.push(next, &[0.5; 40]);
        let samples = take(&queue, 10_000);
        assert_eq!(samples.len(), FADE_OUT + 40);
        let end = &samples[..FADE_OUT];
        assert!(end.windows(3).all(|w| w[2] < w[0] && w[0] - w[2] < 0.01));
        assert_eq!(end[FADE_OUT - 1], 0.0);
        assert_eq!(samples[FADE_OUT..], [0.5; 40]);
        assert_eq!(queue.began_at(), Some(100 + (FADE_OUT / STEREO) as u64));
    }

    #[test]
    fn many_restarts_fade_out_only_once() {
        let queue = SoundQueue::default();
        queue.push(0, &vec![1.0; AHEAD]);
        for _ in 0..5 {
            queue.restart();
        }
        assert_eq!(queue.available(10_000), FADE_OUT / STEREO);
    }

    #[test]
    fn closing_ends_the_wait() {
        let queue = SoundQueue::default();
        queue.push(0, &vec![1.0; AHEAD]);
        queue.close();
        queue.close();
        assert!(queue.is_closed() && queue.wait_for_room().is_none());
        let expected = (FADE_OUT + SILENT_END) / STEREO;
        assert_eq!(queue.available(10_000), expected);
    }
}
