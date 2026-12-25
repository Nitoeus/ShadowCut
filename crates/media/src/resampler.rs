use std::ptr::{self, NonNull};

use ffmpeg_sys_next as ff;

use crate::error::{MediaError, Result, check};
use crate::ffmpeg::Frame;

/// What the editor works with.
pub(crate) const RATE: i32 = 48_000;
pub(crate) const STEREO: usize = 2;

/// How the samples of a frame are stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SampleForm {
    format: i32,
    rate: i32,
    channels: i32,
}

impl SampleForm {
    pub fn of(frame: &Frame) -> Self {
        // SAFETY: the frame is valid.
        let frame = unsafe { &*frame.as_ptr() };
        Self {
            format: frame.format,
            rate: frame.sample_rate,
            channels: frame.ch_layout.nb_channels,
        }
    }

    /// Whether the samples only need to be put next to each other.
    pub fn is_native(self) -> bool {
        self.format == ff::AVSampleFormat::AV_SAMPLE_FMT_FLTP as i32
            && self.rate == RATE
            && (1..=STEREO as i32).contains(&self.channels)
    }
}

/// Turns samples of any form into interleaved stereo at 48 kHz.
pub(crate) struct Resampler {
    context: NonNull<ff::SwrContext>,
    form: SampleForm,
}

// SAFETY: the context is only used through `&mut`.
unsafe impl Send for Resampler {}

impl Resampler {
    /// Prepares for frames like this one.
    pub fn new(frame: &Frame) -> Result<Self> {
        let form = SampleForm::of(frame);
        let mut context = ptr::null_mut();
        // SAFETY: the layouts live until the call ends, and FFmpeg copies them.
        // Freeing the context below also works after a failure.
        unsafe {
            let raw = &*frame.as_ptr();
            let mut stereo: ff::AVChannelLayout = std::mem::zeroed();
            ff::av_channel_layout_default(&mut stereo, STEREO as i32);
            let mut unnamed: ff::AVChannelLayout = std::mem::zeroed();
            let is_named = raw.ch_layout.order != ff::AVChannelOrder::AV_CHANNEL_ORDER_UNSPEC;
            let source = if is_named {
                &raw const raw.ch_layout
            } else {
                ff::av_channel_layout_default(&mut unnamed, form.channels);
                &raw const unnamed
            };
            let code = ff::swr_alloc_set_opts2(
                &mut context,
                &stereo,
                ff::AVSampleFormat::AV_SAMPLE_FMT_FLT,
                RATE,
                source,
                std::mem::transmute::<i32, ff::AVSampleFormat>(raw.format),
                form.rate,
                0,
                ptr::null_mut(),
            );
            check(code, "convert the sound")?;
        }
        let resampler = Self {
            context: NonNull::new(context).ok_or(MediaError::OutOfMemory("convert the sound"))?,
            form,
        };
        let code = unsafe { ff::swr_init(resampler.context.as_ptr()) };
        check(code, "convert the sound")?;
        Ok(resampler)
    }

    pub fn accepts(&self, frame: &Frame) -> bool {
        self.form == SampleForm::of(frame)
    }

    /// Adds the converted samples to `out`. A few stay behind until the next
    /// frame.
    pub fn convert(&mut self, frame: &Frame, out: &mut Vec<f32>) -> Result<()> {
        // SAFETY: the frame has the form this was made for, and `out` has room
        // for as many samples as FFmpeg may write.
        unsafe {
            let raw = &*frame.as_ptr();
            let most = ff::swr_get_out_samples(self.context.as_ptr(), raw.nb_samples);
            let most = check(most, "convert the sound")?;
            let start = out.len();
            out.resize(start + most as usize * STEREO, 0.0);
            let target = out.as_mut_ptr().add(start).cast::<u8>();
            let count = ff::swr_convert(
                self.context.as_ptr(),
                &target,
                most,
                raw.extended_data.cast::<*const u8>(),
                raw.nb_samples,
            );
            let count = check(count, "convert the sound")?;
            out.truncate(start + count as usize * STEREO);
        }
        Ok(())
    }
}

impl Drop for Resampler {
    fn drop(&mut self) {
        let mut context = self.context.as_ptr();
        unsafe { ff::swr_free(&mut context) };
    }
}
