use ffmpeg_sys_next as ff;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_RENDER_TARGET, ID3D11Device, ID3D11Texture2D,
};
use windows::core::Interface;

use crate::error::{Result, check};
use crate::ffmpeg::{BufferRef, Frame};

/// Reusable NV12 frames in video memory, the format the encoder reads directly.
pub struct GpuFramePool {
    frames: BufferRef,
}

impl GpuFramePool {
    pub fn new(device: &ID3D11Device, width: u32, height: u32) -> Result<Self> {
        let device = hardware_device(device)?;
        let frames = unsafe {
            BufferRef::take(
                ff::av_hwframe_ctx_alloc(device.as_ptr()),
                "prepare video memory",
            )
        }?;
        // SAFETY: both contexts were just allocated for D3D11 by FFmpeg.
        unsafe {
            let context: *mut ff::AVHWFramesContext = frames.data();
            (*context).format = ff::AVPixelFormat::AV_PIX_FMT_D3D11;
            (*context).sw_format = ff::AVPixelFormat::AV_PIX_FMT_NV12;
            (*context).width = width as i32;
            (*context).height = height as i32;
            // NVIDIA rejects NV12 texture arrays of this size, so FFmpeg creates
            // single textures on demand and reuses them.
            (*context).initial_pool_size = 0;
            let d3d11: *mut ff::AVD3D11VAFramesContext = (*context).hwctx.cast();
            (*d3d11).BindFlags = D3D11_BIND_RENDER_TARGET.0 as _;
            check(
                ff::av_hwframe_ctx_init(frames.as_ptr()),
                "reserve video memory",
            )?;
        }
        Ok(Self { frames })
    }

    /// Takes a free frame, or creates one if the encoder still uses all others.
    pub fn acquire(&self) -> Result<GpuFrame> {
        let frame = Frame::new()?;
        let code = unsafe { ff::av_hwframe_get_buffer(self.frames.as_ptr(), frame.as_ptr(), 0) };
        check(code, "find a free video frame")?;
        Ok(GpuFrame(frame))
    }

    pub(crate) fn context(&self) -> &BufferRef {
        &self.frames
    }
}

/// One NV12 frame, returned to its pool when dropped.
pub struct GpuFrame(pub(crate) Frame);

impl GpuFrame {
    pub fn texture(&self) -> ID3D11Texture2D {
        // SAFETY: D3D11 frames store the texture in the first data pointer. The
        // clone adds its own reference.
        unsafe {
            let frame = self.0.as_ptr();
            let raw = (*frame).data[0].cast();
            ID3D11Texture2D::from_raw_borrowed(&raw)
                .expect("pool frames always have a texture")
                .clone()
        }
    }

    /// Asks the encoder to make playback possible from this frame.
    pub fn request_keyframe(&mut self) {
        unsafe { (*self.0.as_ptr()).pict_type = ff::AVPictureType::AV_PICTURE_TYPE_I };
    }

    /// Places the frame in time. It may be used again in a later slot, where it
    /// is an ordinary frame until a keyframe is requested.
    pub fn set_slot(&mut self, slot: u64) {
        unsafe {
            (*self.0.as_ptr()).pts = slot as i64;
            (*self.0.as_ptr()).pict_type = ff::AVPictureType::AV_PICTURE_TYPE_NONE;
        }
    }

    pub fn slot(&self) -> i64 {
        unsafe { (*self.0.as_ptr()).pts }
    }
}

/// Lets FFmpeg use the same device as the rest of the program.
pub(crate) fn hardware_device(device: &ID3D11Device) -> Result<BufferRef> {
    // SAFETY: the context is allocated for D3D11, and FFmpeg releases the
    // device reference handed over here.
    unsafe {
        let context = BufferRef::take(
            ff::av_hwdevice_ctx_alloc(ff::AVHWDeviceType::AV_HWDEVICE_TYPE_D3D11VA),
            "share the graphics card with FFmpeg",
        )?;
        let hardware: *mut ff::AVHWDeviceContext = context.data();
        let d3d11: *mut ff::AVD3D11VADeviceContext = (*hardware).hwctx.cast();
        (*d3d11).device = device.clone().into_raw().cast();
        check(
            ff::av_hwdevice_ctx_init(context.as_ptr()),
            "share the graphics card with FFmpeg",
        )?;
        Ok(context)
    }
}
