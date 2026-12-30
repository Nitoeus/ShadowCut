use std::ptr;

use ffmpeg_sys_next as ff;
use windows::Win32::Graphics::Direct3D11::{ID3D11Device, ID3D11Texture2D};
use windows::core::Interface;

use crate::error::{MediaError, Result, check};
use crate::ffmpeg::{CodecContext, Frame};
use crate::gpu_frames::hardware_device;
use crate::reader::MediaReader;
use crate::rotation::turned;
use crate::track_format::TrackFormat;

/// Pictures that callers may hold while decoding continues.
const HELD_FRAMES: i32 = 4;

/// Decodes video with the graphics card, straight into video memory.
pub struct VideoDecoder {
    context: CodecContext,
    turns: u8,
}

/// A decoded NV12 picture in video memory.
pub struct DecodedFrame {
    frame: Frame,
    /// Quarter turns to the right that bring it upright.
    turns: u8,
}

impl VideoDecoder {
    pub fn new(device: &ID3D11Device, format: &TrackFormat) -> Result<Self> {
        let device = hardware_device(device)?;
        let (context, decoder) = CodecContext::for_decoder(format)?;
        // SAFETY: the context is valid and not opened yet.
        let code = unsafe {
            let raw = context.as_ptr();
            (*raw).hw_device_ctx = device.new_ref();
            (*raw).get_format = Some(choose_video_memory);
            (*raw).extra_hw_frames = HELD_FRAMES;
            ff::avcodec_open2(raw, decoder, ptr::null_mut())
        };
        check(code, "start the video decoder")?;
        Ok(Self {
            context,
            turns: format.turns(),
        })
    }

    /// Decodes the packet that `reader` read last.
    pub fn send(&mut self, reader: &MediaReader) -> Result<()> {
        self.context.send_packet(Some(reader.raw_packet()))
    }

    /// Announces the end, so the last pictures come out.
    pub fn finish(&mut self) -> Result<()> {
        self.context.send_packet(None)
    }

    /// Forgets everything, to continue at another position.
    pub fn reset(&mut self) {
        self.context.flush();
    }

    /// Returns `None` if another packet is needed first, or at the end.
    pub fn receive(&mut self) -> Result<Option<DecodedFrame>> {
        let frame = Frame::new()?;
        if !self.context.receive_frame(&frame)? {
            return Ok(None);
        }
        // SAFETY: the decoder just filled in the frame.
        if unsafe { (*frame.as_ptr()).format } != ff::AVPixelFormat::AV_PIX_FMT_D3D11 as i32 {
            return Err(MediaError::Unsupported(
                "video that the graphics card cannot decode",
            ));
        }
        check_colors(colors(&frame))?;
        Ok(Some(DecodedFrame {
            frame,
            turns: self.turns,
        }))
    }
}

/// How the colors of a picture in video memory are stored.
fn colors(frame: &Frame) -> ff::AVPixelFormat {
    // SAFETY: pictures in video memory belong to a pool that describes them.
    unsafe {
        let pool = (*frame.as_ptr()).hw_frames_ctx.as_ref();
        pool.map_or(ff::AVPixelFormat::AV_PIX_FMT_NONE, |pool| {
            (*pool.data.cast::<ff::AVHWFramesContext>()).sw_format
        })
    }
}

/// Everything after the decoder expects 8 bits per color. Others would turn
/// green or stay empty.
fn check_colors(colors: ff::AVPixelFormat) -> Result<()> {
    if colors == ff::AVPixelFormat::AV_PIX_FMT_NV12 {
        return Ok(());
    }
    Err(MediaError::Unsupported(
        "video in a color format that is not supported, such as 10-bit or HDR",
    ))
}

impl DecodedFrame {
    /// When the picture is shown, in ticks of its track.
    pub fn ticks(&self) -> i64 {
        unsafe { (*self.frame.as_ptr()).pts }
    }

    /// Width and height of the upright picture.
    pub fn size(&self) -> (u32, u32) {
        turned(self.stored_size(), self.turns)
    }

    pub(crate) fn turns(&self) -> u8 {
        self.turns
    }

    /// Width and height of the picture in its texture, where it may lie on its
    /// side.
    pub(crate) fn stored_size(&self) -> (u32, u32) {
        // SAFETY: the decoder filled in the frame.
        let frame = unsafe { &*self.frame.as_ptr() };
        (frame.width.max(0) as u32, frame.height.max(0) as u32)
    }

    /// The texture and the layer inside that hold the picture. The texture may
    /// be a little larger than the picture.
    pub(crate) fn texture(&self) -> (ID3D11Texture2D, u32) {
        // SAFETY: D3D11 frames store the texture and the layer in the first two
        // data pointers. The clone adds its own reference.
        unsafe {
            let data = (*self.frame.as_ptr()).data;
            let raw = data[0].cast();
            let texture = ID3D11Texture2D::from_raw_borrowed(&raw)
                .expect("decoded frames always have a texture")
                .clone();
            (texture, data[1] as usize as u32)
        }
    }
}

/// Picks decoding into video memory from what the decoder offers.
unsafe extern "C" fn choose_video_memory(
    _context: *mut ff::AVCodecContext,
    mut offered: *const ff::AVPixelFormat,
) -> ff::AVPixelFormat {
    // SAFETY: the list ends with `AV_PIX_FMT_NONE`.
    unsafe {
        while *offered != ff::AVPixelFormat::AV_PIX_FMT_NONE {
            if *offered == ff::AVPixelFormat::AV_PIX_FMT_D3D11 {
                return *offered;
            }
            offered = offered.add(1);
        }
    }
    ff::AVPixelFormat::AV_PIX_FMT_NONE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_accepts_8_bits_per_color() {
        assert!(check_colors(ff::AVPixelFormat::AV_PIX_FMT_NV12).is_ok());
        for colors in [
            ff::AVPixelFormat::AV_PIX_FMT_P010LE,
            ff::AVPixelFormat::AV_PIX_FMT_VUYX,
            ff::AVPixelFormat::AV_PIX_FMT_NONE,
        ] {
            let error = check_colors(colors).unwrap_err().to_string();
            assert!(error.contains("not supported"), "{error}");
        }
    }
}
