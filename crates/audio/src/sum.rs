use crate::format::CHANNELS;

const STEREO: usize = CHANNELS as usize;

/// Adds sounds together and keeps loud moments from distorting.
pub struct Mixer {
    gain: f32,
}

impl Default for Mixer {
    fn default() -> Self {
        Self::new()
    }
}

impl Mixer {
    pub fn new() -> Self {
        Self { gain: 1.0 }
    }

    /// Replaces `out` with the sum of all tracks, which have the same length.
    pub fn mix<T: AsRef<[f32]>>(&mut self, tracks: &[T], out: &mut Vec<f32>) {
        let length = tracks
            .first()
            .map_or(out.len(), |track| track.as_ref().len());
        out.clear();
        out.resize(length, 0.0);
        for track in tracks {
            for (sum, sample) in out.iter_mut().zip(track.as_ref()) {
                *sum += sample;
            }
        }
        for frame in out.as_chunks_mut::<STEREO>().0 {
            /// Takes about a quarter of a second to become loud again.
            const RECOVERY: f32 = 1.0 / 12_000.0;
            let peak = frame.iter().fold(0.0_f32, |peak, s| peak.max(s.abs()));
            self.gain = (self.gain + RECOVERY).min(1.0);
            if peak * self.gain > 1.0 {
                self.gain = 1.0 / peak;
            }
            *frame = frame.map(|sample| sample * self.gain);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_exceeds_the_limit() {
        let mut out = Vec::new();
        let mut mixer = Mixer::new();
        mixer.mix(&[vec![0.75; 8], vec![0.75; 8]], &mut out);
        assert!(out.iter().all(|&sample| sample <= 1.0 && sample > 0.9));
        mixer.mix(&[vec![0.1; 48_000], vec![0.1; 48_000]], &mut out);
        assert!((out[47_999] - 0.2).abs() < 1e-6);
    }
}
