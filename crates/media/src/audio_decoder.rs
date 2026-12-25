use std::ptr;

use ffmpeg_sys_next as ff;

use crate::error::{Result, check};
use crate::ffmpeg::{CodecContext, Frame};
use crate::reader::{MediaReader, known_ticks};
use crate::resampler::{RATE, Resampler, STEREO, SampleForm};
use crate::track_format::TrackFormat;

/// Times that differ less than this are only rounded, 50 ms.
const LARGEST_ROUNDING: i64 = 2400;

/// Decodes one audio track to interleaved stereo samples at 48 kHz.
pub struct AudioDecoder {
    context: CodecContext,
    frame: Frame,
    /// Only for tracks in another form.
    resampler: Option<Resampler>,
    clock: Clock,
}

impl AudioDecoder {
    pub fn new(format: &TrackFormat) -> Result<Self> {
        let (context, decoder) = CodecContext::for_decoder(format)?;
        let code = unsafe { ff::avcodec_open2(context.as_ptr(), decoder, ptr::null_mut()) };
        check(code, "start the audio decoder")?;
        Ok(Self {
            context,
            frame: Frame::new()?,
            resampler: None,
            clock: Clock::new(format.ticks_per_second()),
        })
    }

    /// Forgets everything, to continue at another position.
    pub fn reset(&mut self) {
        self.context.flush();
        self.resampler = None;
        self.clock.next = None;
    }

    /// Decodes the packet that `reader` read last. `take` receives the samples
    /// and the number of the first one, counted from the start of the track.
    pub fn decode(
        &mut self,
        reader: &MediaReader,
        mut take: impl FnMut(i64, &[f32]),
    ) -> Result<()> {
        // A damaged part is silent, and the rest is still heard.
        if !self.context.send_if_valid(reader.raw_packet())? {
            return Ok(());
        }
        let first = reader.first_ticks();
        let mut samples = Vec::new();
        while self.context.receive_frame(&self.frame)? {
            samples.clear();
            let is_exact = SampleForm::of(&self.frame).is_native();
            if is_exact {
                self.interleave(&mut samples);
            } else {
                self.resample(&mut samples)?;
            }
            let ticks = known_ticks(unsafe { (*self.frame.as_ptr()).pts });
            let ticks = ticks.map(|ticks| ticks - first);
            let count = (samples.len() / STEREO) as i64;
            take(self.clock.place(ticks, count, is_exact), &samples);
        }
        Ok(())
    }

    fn resample(&mut self, samples: &mut Vec<f32>) -> Result<()> {
        let resampler = match self.resampler.take() {
            Some(resampler) if resampler.accepts(&self.frame) => resampler,
            _ => Resampler::new(&self.frame)?,
        };
        self.resampler
            .insert(resampler)
            .convert(&self.frame, samples)
    }

    /// Only for frames in the native form.
    fn interleave(&self, samples: &mut Vec<f32>) {
        // SAFETY: the decoder filled in the frame, which has one plane of
        // `nb_samples` floats per channel in this form.
        unsafe {
            let frame = &*self.frame.as_ptr();
            let channels = frame.ch_layout.nb_channels;
            let plane = |index: i32| {
                let index = index.min(channels - 1) as usize;
                std::slice::from_raw_parts(
                    frame.data[index].cast::<f32>(),
                    frame.nb_samples as usize,
                )
            };
            for (left, right) in plane(0).iter().zip(plane(1)) {
                samples.extend([*left, *right]);
            }
        }
    }
}

/// Finds the place of decoded samples.
struct Clock {
    ticks_per_second: i64,
    /// Where the next samples start if nothing is missing.
    next: Option<i64>,
}

impl Clock {
    fn new(ticks_per_second: u32) -> Self {
        Self {
            ticks_per_second: i64::from(ticks_per_second.max(1)),
            next: None,
        }
    }

    /// The number of the first of `count` samples. Unless both the samples and
    /// their times are exact, rounding would make every frame click.
    fn place(&mut self, ticks: Option<i64>, count: i64, is_exact: bool) -> i64 {
        let told = ticks.map(|ticks| ticks * i64::from(RATE) / self.ticks_per_second);
        let is_exact = is_exact && self.ticks_per_second % i64::from(RATE) == 0;
        let start = match (told, self.next) {
            (Some(told), Some(next)) if !is_exact && (told - next).abs() < LARGEST_ROUNDING => next,
            (told, next) => told.or(next).unwrap_or(0),
        };
        self.next = Some(start + count);
        start
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_times_are_kept() {
        let mut clock = Clock::new(48_000);
        assert_eq!(clock.place(Some(0), 1024, true), 0);
        assert_eq!(clock.place(Some(1030), 1024, true), 1030);
    }

    #[test]
    fn rounded_times_continue_without_a_gap() {
        let mut clock = Clock::new(1000);
        assert_eq!(clock.place(Some(10), 1000, true), 480);
        assert_eq!(clock.place(Some(31), 1000, true), 1480);
        assert_eq!(clock.place(None, 1000, true), 2480);
        // Something is really missing.
        assert_eq!(clock.place(Some(500), 1000, true), 24_000);
    }

    #[test]
    fn resampled_frames_follow_each_other() {
        let mut clock = Clock::new(44_100);
        assert_eq!(clock.place(Some(0), 1237, false), 0);
        assert_eq!(clock.place(Some(1152), 1254, false), 1237);
    }
}
