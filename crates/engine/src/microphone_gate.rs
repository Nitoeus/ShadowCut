use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use shadowcut_audio::{CHANNELS, SAMPLE_RATE};

/// Keeps the end of the last word when the key is released a little early.
const HOLD_FRAMES: u32 = SAMPLE_RATE / 1000 * 150;
/// Fading within 5 ms avoids a click.
const FADE_STEP: f32 = 1000.0 / (SAMPLE_RATE as f32 * 5.0);

/// Lets the microphone through only while it is open, for push-to-talk.
#[derive(Clone, Debug)]
pub struct MicrophoneGate(Arc<AtomicBool>);

impl MicrophoneGate {
    pub fn new(open: bool) -> Self {
        Self(Arc::new(AtomicBool::new(open)))
    }

    pub fn set_open(&self, open: bool) {
        self.0.store(open, Ordering::Relaxed);
    }

    pub fn is_open(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// Applies a gate to sound, with soft edges.
pub(crate) struct GateFilter {
    gate: MicrophoneGate,
    gain: f32,
    hold: u32,
}

impl GateFilter {
    pub fn new(gate: MicrophoneGate) -> Self {
        Self {
            gate,
            gain: 0.0,
            hold: 0,
        }
    }

    /// Replaces the content of `out` with the filtered `samples`.
    pub fn apply(&mut self, samples: &[f32], out: &mut Vec<f32>) {
        out.clear();
        if self.gate.is_open() {
            self.hold = HOLD_FRAMES;
        }
        for frame in samples.chunks_exact(usize::from(CHANNELS)) {
            let step = if self.hold > 0 { FADE_STEP } else { -FADE_STEP };
            self.gain = (self.gain + step).clamp(0.0, 1.0);
            self.hold = self.hold.saturating_sub(1);
            out.extend(frame.iter().map(|sample| sample * self.gain));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Filters `millis` of constant sound and returns the left channel.
    fn filter(filter: &mut GateFilter, millis: u32) -> Vec<f32> {
        let frames = (SAMPLE_RATE / 1000 * millis) as usize;
        let mut out = Vec::new();
        filter.apply(&vec![1.0; frames * usize::from(CHANNELS)], &mut out);
        out.into_iter().step_by(usize::from(CHANNELS)).collect()
    }

    #[test]
    fn stays_silent_until_opened() {
        let gate = MicrophoneGate::new(false);
        let mut gated = GateFilter::new(gate.clone());
        assert!(filter(&mut gated, 50).iter().all(|&sample| sample == 0.0));
        gate.set_open(true);
        let sound = filter(&mut gated, 50);
        assert!(sound[0] > 0.0 && sound[0] < 0.01);
        assert_eq!(sound.last(), Some(&1.0));
    }

    #[test]
    fn keeps_the_last_word_and_then_fades_out() {
        let gate = MicrophoneGate::new(true);
        let mut gated = GateFilter::new(gate.clone());
        filter(&mut gated, 10);
        gate.set_open(false);
        assert_eq!(filter(&mut gated, 100).last(), Some(&1.0));
        let ending = filter(&mut gated, 100);
        assert_eq!(ending.last(), Some(&0.0));
        let steepest = ending
            .windows(2)
            .map(|pair| (pair[1] - pair[0]).abs())
            .fold(0.0, f32::max);
        assert!(steepest <= FADE_STEP * 1.01);
    }
}
