//! Plays sound faster or slower, which also makes it higher or deeper.

const STEREO: usize = shadowcut_audio::CHANNELS as usize;

pub struct Stretch {
    speed: f64,
    /// The original samples that are not used up yet.
    waiting: Vec<f32>,
    /// The place of the next sample among them, in frames.
    place: f64,
}

impl Stretch {
    pub fn new(speed: f32) -> Self {
        Self {
            speed: f64::from(speed),
            waiting: Vec::new(),
            place: 0.0,
        }
    }

    /// Whether sound passes through without any change.
    pub fn is_neutral(&self) -> bool {
        self.speed == 1.0
    }

    /// Fills `samples`. `read` provides the original ones, and must fill all.
    pub fn fill(&mut self, samples: &mut [f32], read: impl FnOnce(&mut [f32])) {
        let frames = samples.len() / STEREO;
        let last = self.place + frames.saturating_sub(1) as f64 * self.speed;
        // One more, because every sample lies between two original ones.
        let needed = (last as usize + 2) * STEREO;
        let known = self.waiting.len();
        if needed > known {
            self.waiting.resize(needed, 0.0);
            read(&mut self.waiting[known..]);
        }
        for frame in samples.as_chunks_mut::<STEREO>().0 {
            let first = self.place as usize;
            let part = (self.place - first as f64) as f32;
            for (channel, sample) in frame.iter_mut().enumerate() {
                let before = self.waiting[first * STEREO + channel];
                let after = self.waiting[(first + 1) * STEREO + channel];
                *sample = before + (after - before) * part;
            }
            self.place += self.speed;
        }
        let used = (self.place as usize).min(self.waiting.len() / STEREO);
        self.waiting.drain(..used * STEREO);
        self.place -= used as f64;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Stretches a ramp, whose samples tell where they come from.
    fn places(speed: f32, blocks: &[usize]) -> Vec<f32> {
        let mut stretch = Stretch::new(speed);
        let mut next = 0;
        let mut all = Vec::new();
        for &frames in blocks {
            let mut samples = vec![0.0; frames * STEREO];
            stretch.fill(&mut samples, |original| {
                for frame in original.as_chunks_mut::<STEREO>().0 {
                    frame.fill(next as f32);
                    next += 1;
                }
            });
            all.extend(samples.as_chunks::<STEREO>().0.iter().map(|frame| frame[0]));
        }
        all
    }

    #[test]
    fn follows_the_speed_across_blocks() {
        for speed in [0.5, 1.5, 2.0] {
            let expected: Vec<_> = (0..60).map(|frame| frame as f32 * speed).collect();
            assert_eq!(places(speed, &[60]), expected);
            assert_eq!(places(speed, &[7, 1, 30, 2, 20]), expected);
        }
    }
}
