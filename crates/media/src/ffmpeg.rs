//! Owning wrappers that free FFmpeg objects exactly once.

use std::ffi::{CStr, c_int};
use std::ptr::{self, NonNull};

use ffmpeg_sys_next as ff;

use crate::error::{MediaError, Result, check};
use crate::track_format::TrackFormat;

pub(crate) struct CodecContext(NonNull<ff::AVCodecContext>);

// SAFETY: a codec context may move between threads as long as only one uses it,
// which `&mut` guarantees.
unsafe impl Send for CodecContext {}

impl CodecContext {
    pub fn for_encoder(name: &CStr, label: &'static str) -> Result<(Self, *const ff::AVCodec)> {
        let codec = unsafe { ff::avcodec_find_encoder_by_name(name.as_ptr()) };
        if codec.is_null() {
            return Err(MediaError::EncoderMissing(label));
        }
        let context = NonNull::new(unsafe { ff::avcodec_alloc_context3(codec) })
            .ok_or(MediaError::OutOfMemory("prepare an encoder"))?;
        Ok((Self(context), codec))
    }

    pub fn for_decoder(format: &TrackFormat) -> Result<(Self, *const ff::AVCodec)> {
        // SAFETY: the parameters are valid as long as the format.
        let codec = find_decoder(unsafe { (*format.as_ptr()).codec_id });
        if codec.is_null() {
            return Err(MediaError::Unsupported("a format that cannot be played"));
        }
        let context = NonNull::new(unsafe { ff::avcodec_alloc_context3(codec) })
            .map(Self)
            .ok_or(MediaError::OutOfMemory("prepare a decoder"))?;
        // SAFETY: the context is valid and not opened yet.
        let code = unsafe {
            (*context.as_ptr()).pkt_timebase = rational(1, format.ticks_per_second());
            ff::avcodec_parameters_to_context(context.as_ptr(), format.as_ptr())
        };
        check(code, "prepare a decoder")?;
        Ok((context, codec))
    }

    pub fn as_ptr(&self) -> *mut ff::AVCodecContext {
        self.0.as_ptr()
    }

    pub fn set_option(&mut self, name: &CStr, value: &CStr) -> Result<()> {
        let code =
            unsafe { ff::av_opt_set((*self.as_ptr()).priv_data, name.as_ptr(), value.as_ptr(), 0) };
        check(code, "apply an encoder setting").map(drop)
    }

    /// Sends one frame, or the end of the stream when `frame` is null.
    ///
    /// # Safety
    /// `frame` must be null or a valid frame in the encoder's format.
    pub unsafe fn send(&mut self, frame: *const ff::AVFrame) -> Result<()> {
        let code = unsafe { ff::avcodec_send_frame(self.as_ptr(), frame) };
        check(code, "encode a frame").map(drop)
    }

    /// Sends one packet to a decoder, or the end of the stream.
    pub fn send_packet(&mut self, packet: Option<&Packet>) -> Result<()> {
        let packet = packet.map_or(ptr::null(), |packet| packet.as_ptr().cast_const());
        let code = unsafe { ff::avcodec_send_packet(self.as_ptr(), packet) };
        check(code, "decode a part of the file").map(drop)
    }

    /// Like [`Self::send_packet`], but returns `false` for a damaged packet.
    pub fn send_if_valid(&mut self, packet: &Packet) -> Result<bool> {
        let code = unsafe { ff::avcodec_send_packet(self.as_ptr(), packet.as_ptr()) };
        if code == ff::AVERROR_INVALIDDATA {
            return Ok(false);
        }
        check(code, "decode a part of the file").map(|_| true)
    }

    /// Fetches the next decoded frame, if there is one.
    pub fn receive_frame(&mut self, frame: &Frame) -> Result<bool> {
        let code = unsafe { ff::avcodec_receive_frame(self.as_ptr(), frame.as_ptr()) };
        if code == ff::AVERROR(ff::EAGAIN) || code == ff::AVERROR_EOF {
            return Ok(false);
        }
        check(code, "decode a part of the file").map(|_| true)
    }

    /// Forgets everything that was sent, to continue somewhere else.
    pub fn flush(&mut self) {
        unsafe { ff::avcodec_flush_buffers(self.as_ptr()) };
    }

    /// Fetches the next finished packet, if there is one.
    pub fn receive(&mut self, packet: &mut Packet) -> Result<bool> {
        let code = unsafe { ff::avcodec_receive_packet(self.as_ptr(), packet.as_ptr()) };
        if code == ff::AVERROR(ff::EAGAIN) || code == ff::AVERROR_EOF {
            return Ok(false);
        }
        check(code, "read an encoded frame").map(|_| true)
    }
}

/// Prefers the decoder that can use the graphics card. For AV1, FFmpeg would
/// pick one that only uses the processor.
fn find_decoder(codec: ff::AVCodecID) -> *const ff::AVCodec {
    // SAFETY: FFmpeg only looks these up in its lists.
    unsafe {
        let own = match codec {
            ff::AVCodecID::AV_CODEC_ID_AV1 => ff::avcodec_find_decoder_by_name(c"av1".as_ptr()),
            _ => ptr::null(),
        };
        if own.is_null() {
            ff::avcodec_find_decoder(codec)
        } else {
            own
        }
    }
}

impl Drop for CodecContext {
    fn drop(&mut self) {
        let mut context = self.as_ptr();
        unsafe { ff::avcodec_free_context(&mut context) };
    }
}

pub(crate) struct Frame(NonNull<ff::AVFrame>);

// SAFETY: frames are plain reference-counted buffers with a single owner here.
unsafe impl Send for Frame {}

impl Frame {
    pub fn new() -> Result<Self> {
        NonNull::new(unsafe { ff::av_frame_alloc() })
            .map(Self)
            .ok_or(MediaError::OutOfMemory("hold a frame"))
    }

    pub fn as_ptr(&self) -> *mut ff::AVFrame {
        self.0.as_ptr()
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        let mut frame = self.as_ptr();
        unsafe { ff::av_frame_free(&mut frame) };
    }
}

pub(crate) struct Packet(NonNull<ff::AVPacket>);

// SAFETY: packets are plain reference-counted buffers with a single owner here.
unsafe impl Send for Packet {}

impl Packet {
    pub fn new() -> Result<Self> {
        NonNull::new(unsafe { ff::av_packet_alloc() })
            .map(Self)
            .ok_or(MediaError::OutOfMemory("hold an encoded frame"))
    }

    pub fn as_ptr(&self) -> *mut ff::AVPacket {
        self.0.as_ptr()
    }
}

impl Drop for Packet {
    fn drop(&mut self) {
        let mut packet = self.as_ptr();
        unsafe { ff::av_packet_free(&mut packet) };
    }
}

/// A counted reference to an FFmpeg object, such as a hardware device.
pub(crate) struct BufferRef(NonNull<ff::AVBufferRef>);

// SAFETY: FFmpeg counts buffer references atomically.
unsafe impl Send for BufferRef {}

impl BufferRef {
    /// # Safety
    /// `buffer` must be null or a reference this value may take over.
    pub unsafe fn take(buffer: *mut ff::AVBufferRef, purpose: &'static str) -> Result<Self> {
        NonNull::new(buffer)
            .map(Self)
            .ok_or(MediaError::OutOfMemory(purpose))
    }

    pub fn as_ptr(&self) -> *mut ff::AVBufferRef {
        self.0.as_ptr()
    }

    /// The object behind the reference.
    pub fn data<T>(&self) -> *mut T {
        unsafe { (*self.as_ptr()).data.cast() }
    }

    pub fn new_ref(&self) -> *mut ff::AVBufferRef {
        unsafe { ff::av_buffer_ref(self.as_ptr()) }
    }
}

impl Drop for BufferRef {
    fn drop(&mut self) {
        let mut buffer = self.as_ptr();
        unsafe { ff::av_buffer_unref(&mut buffer) };
    }
}

pub(crate) fn rational(numerator: u32, denominator: u32) -> ff::AVRational {
    ff::AVRational {
        num: numerator as c_int,
        den: denominator as c_int,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_decoders_that_use_the_graphics_card() {
        for (codec, name) in [
            (ff::AVCodecID::AV_CODEC_ID_AV1, c"av1"),
            (ff::AVCodecID::AV_CODEC_ID_H264, c"h264"),
            (ff::AVCodecID::AV_CODEC_ID_HEVC, c"hevc"),
        ] {
            // SAFETY: descriptions of decoders are never freed, and their names
            // end with a NUL.
            let found = unsafe { CStr::from_ptr((*find_decoder(codec)).name) };
            assert_eq!(found, name);
        }
    }
}
