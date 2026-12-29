use std::ffi::CStr;
use std::ptr;

use ffmpeg_sys_next as ff;

use crate::error::{Result, check};
use crate::ffmpeg::{CodecContext, Packet, rational};
use crate::gpu_frames::{GpuFrame, GpuFramePool};
use crate::packet::EncodedPacket;
use crate::settings::{RateControl, VideoSettings};
use crate::track_format::TrackFormat;

/// Encodes frames from video memory with the GPU's dedicated encoder.
pub struct VideoEncoder {
    context: CodecContext,
    packet: Packet,
}

/// Frames that are encoded at the same time when nobody waits for the result.
const FILE_DELAY: &CStr = c"8";

impl VideoEncoder {
    /// Returns every frame as soon as possible, for recording.
    pub fn new(settings: &VideoSettings, pool: &GpuFramePool) -> Result<Self> {
        Self::open(settings, pool, RateControl::Variable, c"0")
    }

    /// Finishes a whole file sooner, but returns its frames later.
    pub fn for_file(
        settings: &VideoSettings,
        rate: RateControl,
        pool: &GpuFramePool,
    ) -> Result<Self> {
        Self::open(settings, pool, rate, FILE_DELAY)
    }

    fn open(
        settings: &VideoSettings,
        pool: &GpuFramePool,
        rate: RateControl,
        delay: &CStr,
    ) -> Result<Self> {
        let codec = settings.codec;
        let peak = match rate {
            RateControl::Variable => settings.peak_bitrate(),
            RateControl::Constant => settings.bitrate,
        };
        let (mut context, encoder) =
            CodecContext::for_encoder(codec.encoder_name(), codec.label())?;
        // SAFETY: the context is valid and not opened yet.
        unsafe {
            let raw = context.as_ptr();
            (*raw).width = settings.width as i32;
            (*raw).height = settings.height as i32;
            (*raw).time_base = rational(1, settings.fps);
            (*raw).framerate = rational(settings.fps, 1);
            (*raw).pix_fmt = ff::AVPixelFormat::AV_PIX_FMT_D3D11;
            (*raw).sw_pix_fmt = ff::AVPixelFormat::AV_PIX_FMT_NV12;
            (*raw).bit_rate = settings.bitrate as i64;
            (*raw).rc_max_rate = peak as i64;
            (*raw).rc_buffer_size = i32::try_from(settings.bitrate * 2).unwrap_or(i32::MAX);
            // One keyframe per second keeps seeking and cutting quick.
            (*raw).gop_size = settings.fps as i32;
            (*raw).max_b_frames = 0;
            (*raw).colorspace = ff::AVColorSpace::AVCOL_SPC_BT709;
            (*raw).color_primaries = ff::AVColorPrimaries::AVCOL_PRI_BT709;
            (*raw).color_trc = ff::AVColorTransferCharacteristic::AVCOL_TRC_BT709;
            (*raw).color_range = ff::AVColorRange::AVCOL_RANGE_MPEG;
            (*raw).flags |= ff::AV_CODEC_FLAG_GLOBAL_HEADER as i32;
            (*raw).hw_frames_ctx = pool.context().new_ref();
        }
        context.set_option(c"preset", settings.preset())?;
        context.set_option(c"rc", rate.option())?;
        // Lookahead and temporal AQ run on the same GPU cores as the game.
        context.set_option(c"rc-lookahead", c"0")?;
        context.set_option(c"delay", delay)?;
        // Makes requested keyframes usable as the start of a file.
        context.set_option(c"forced-idr", c"1")?;
        let code = unsafe { ff::avcodec_open2(context.as_ptr(), encoder, ptr::null_mut()) };
        check(code, "start the video encoder")?;
        Ok(Self {
            context,
            packet: Packet::new()?,
        })
    }

    pub fn format(&self) -> Result<TrackFormat> {
        TrackFormat::new(&self.context, None)
    }

    /// Hands over a frame and returns the packets that became ready to `write`.
    pub fn encode(
        &mut self,
        frame: &GpuFrame,
        write: impl FnMut(&EncodedPacket<'_>),
    ) -> Result<()> {
        unsafe { self.context.send(frame.0.as_ptr()) }?;
        self.drain(write)
    }

    /// Encodes everything still in flight.
    pub fn finish(&mut self, write: impl FnMut(&EncodedPacket<'_>)) -> Result<()> {
        unsafe { self.context.send(ptr::null()) }?;
        self.drain(write)
    }

    fn drain(&mut self, mut write: impl FnMut(&EncodedPacket<'_>)) -> Result<()> {
        while self.context.receive(&mut self.packet)? {
            write(&EncodedPacket {
                // A missing duration would make the last frame vanish.
                duration: 1,
                ..EncodedPacket::new(&self.packet)
            });
        }
        Ok(())
    }
}
