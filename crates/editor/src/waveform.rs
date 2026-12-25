use std::ops::Range;

use shadowcut_audio::{CHANNELS, SAMPLE_RATE};

use crate::error::Result;
use crate::footage::Footage;
use crate::sound_source::{SoundSource, frame_at};
use crate::spans::Span;

const PEAKS_PER_SECOND: usize = 100;
const SAMPLES_PER_PEAK: usize = SAMPLE_RATE as usize / PEAKS_PER_SECOND * CHANNELS as usize;
/// Seconds of sound that are examined at once.
const BLOCK_SECONDS: i64 = 5;
/// Shows quiet sounds larger than they are.
const CONTRAST: f32 = 0.6;

/// How loud a sound is over time, a hundred times per second.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Peaks(Vec<u8>);

impl Peaks {
    fn add(&mut self, samples: &[f32]) {
        self.0.extend(samples.chunks(SAMPLES_PER_PEAK).map(|chunk| {
            let peak = chunk.iter().fold(0.0_f32, |peak, s| peak.max(s.abs()));
            (peak.min(1.0) * 255.0).round() as u8
        }));
    }

    /// The loudest moment between two times, from 0 to 1.
    fn between(&self, start: i64, end: i64) -> f32 {
        let index = |time: i64| (time.max(0) * PEAKS_PER_SECOND as i64 / 1_000_000) as usize;
        let first = index(start).min(self.0.len());
        let last = (index(end - 1) + 1).clamp(first, self.0.len());
        let peak = self.0[first..last].iter().max();
        peak.map_or(0.0, |&peak| f32::from(peak) / 255.0)
    }

    /// How much of the sound is known, in microseconds.
    pub fn length(&self) -> i64 {
        self.0.len() as i64 * 1_000_000 / PEAKS_PER_SECOND as i64
    }

    /// Draws some columns of a picture as the opacity of each pixel. `part` is
    /// what a column shows of the footage, and how loud it is.
    pub fn draw(
        &self,
        pixels: &mut [u8],
        (width, height): (usize, usize),
        columns: Range<usize>,
        part: impl Fn(usize) -> (Span, f32),
    ) {
        for column in columns {
            let (span, volume) = part(column);
            let peak = self.between(span.start, span.end.max(span.start + 1));
            let size = (peak * volume).min(1.0).powf(CONTRAST) * height as f32;
            // Silence stays visible as a thin line.
            let size = (size.round() as usize).clamp(1, height.max(1));
            let drawn = (height - size) / 2..(height + size) / 2;
            for row in 0..height {
                pixels[row * width + column] = if drawn.contains(&row) { 255 } else { 0 };
            }
        }
    }
}
/// Examines all sounds of a clip. `progress` receives what is known so far and
/// returns whether to continue.
pub fn read_peaks(
    footage: &Footage,
    mut progress: impl FnMut(&[Peaks]) -> bool,
) -> Result<Vec<Peaks>> {
    let length = frame_at(footage.info().length);
    let mut source = SoundSource::open(footage)?;
    let mut peaks = vec![Peaks::default(); source.track_count()];
    let mut samples = vec![Vec::new(); source.track_count()];
    let block = BLOCK_SECONDS * i64::from(SAMPLE_RATE);
    for start in (0..length).step_by(block as usize) {
        source.read(start, block.min(length - start) as usize, &mut samples)?;
        for (peaks, samples) in peaks.iter_mut().zip(&samples) {
            peaks.add(samples);
        }
        if !progress(&peaks) {
            break;
        }
    }
    Ok(peaks)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_loudest_moments() {
        let mut peaks = Peaks::default();
        let mut samples = vec![0.0; 3 * SAMPLES_PER_PEAK];
        samples[SAMPLES_PER_PEAK + 7] = -0.5;
        samples[2 * SAMPLES_PER_PEAK] = 3.0;
        peaks.add(&samples);
        assert_eq!(peaks.0, [0, 128, 255]);
        assert_eq!(peaks.between(0, 10_000), 0.0);
        assert_eq!(peaks.between(0, 30_000), 1.0);
        assert_eq!(peaks.between(900_000, 910_000), 0.0);
    }

    #[test]
    fn draws_around_the_middle() {
        let peaks = Peaks(vec![0, 255]);
        let mut pixels = vec![7; 2 * 5];
        peaks.draw(&mut pixels, (2, 5), 0..2, |column| {
            let start = column as i64 * 10_000;
            let end = start + 10_000;
            (Span { start, end }, 1.0)
        });
        let column = |x: usize| {
            pixels
                .iter()
                .skip(x)
                .step_by(2)
                .copied()
                .collect::<Vec<_>>()
        };
        assert_eq!(column(0), [0, 0, 255, 0, 0]);
        assert_eq!(column(1), [255; 5]);
    }
}
