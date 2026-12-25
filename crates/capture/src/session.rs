use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use shadowcut_platform::{During, keep_com_loaded};
use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Graphics::Capture::{
    Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::System::WinRT::Direct3D11::{
    CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::core::{IInspectable, Interface, factory};

use crate::display::Display;
use crate::error::{CaptureError, Result};
use crate::gpu::GpuDevice;

/// Frames Windows may queue while the receiver holds on to earlier ones.
const SPARE_FRAMES: i32 = 3;

#[derive(Clone, Copy, Debug)]
pub struct CaptureOptions {
    pub min_update_interval: Duration,
    pub show_cursor: bool,
    /// How many frames the receiver keeps at the same time.
    pub held_frames: u32,
}

/// A captured frame in video memory. Windows reuses its buffer once dropped.
pub struct Frame {
    pub texture: ID3D11Texture2D,
    /// Time since boot at which Windows composed the frame.
    pub timestamp: Duration,
    buffer: Direct3D11CaptureFrame,
}

// SAFETY: the frame pool is free-threaded, and the D3D11 device is created with
// multithread protection.
unsafe impl Send for Frame {}

impl Drop for Frame {
    fn drop(&mut self) {
        // Fails only if capture has already ended.
        let _ = self.buffer.Close();
    }
}

/// Captures a monitor until dropped.
pub struct CaptureSession {
    session: GraphicsCaptureSession,
    pool: Direct3D11CaptureFramePool,
    frame_arrived: i64,
}

impl CaptureSession {
    /// Starts capturing. `on_frame` runs on a system thread, one frame at a time.
    pub fn start<F>(
        gpu: &GpuDevice,
        display: &Display,
        options: CaptureOptions,
        on_frame: F,
    ) -> Result<Self>
    where
        F: FnMut(Frame) + Send + 'static,
    {
        if !is_supported().during("check capture support")? {
            return Err(CaptureError::Unsupported);
        }

        let item = capture_item(display).during("select the monitor")?;
        let device = winrt_device(gpu).during("share the graphics card with capture")?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            &device,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            SPARE_FRAMES + options.held_frames as i32,
            item.Size().during("read the monitor size")?,
        )
        .during("create the capture buffer")?;

        let on_frame = Mutex::new(on_frame);
        let handler =
            TypedEventHandler::<Direct3D11CaptureFramePool, IInspectable>::new(move |pool, _| {
                let Some(pool) = pool.as_ref() else {
                    return Ok(());
                };
                // Taking the frame under the lock keeps frames in order.
                let mut on_frame = on_frame.lock().unwrap_or_else(PoisonError::into_inner);
                on_frame(unpack(pool.TryGetNextFrame()?)?);
                Ok(())
            });
        let frame_arrived = pool
            .FrameArrived(&handler)
            .during("listen for captured frames")?;
        let session = pool
            .CreateCaptureSession(&item)
            .during("create the capture session")?;
        let capture = Self {
            session,
            pool,
            frame_arrived,
        };

        capture
            .session
            .SetIsCursorCaptureEnabled(options.show_cursor)
            .during("set cursor visibility")?;
        // Older Windows versions lack these two. Capture still works, with a
        // border around the screen or at up to 60 FPS.
        let _ = capture.session.SetIsBorderRequired(false);
        let interval = TimeSpan::from_micros(options.min_update_interval.as_micros() as i64);
        let _ = capture.session.SetMinUpdateInterval(interval);

        capture.session.StartCapture().during("start capturing")?;
        Ok(capture)
    }
}

impl Drop for CaptureSession {
    fn drop(&mut self) {
        // Nothing useful can be done if Windows already closed the session.
        let _ = self.pool.RemoveFrameArrived(self.frame_arrived);
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

fn is_supported() -> windows::core::Result<bool> {
    // Must come before the first use of capture.
    keep_com_loaded();
    GraphicsCaptureSession::IsSupported()
}

fn capture_item(display: &Display) -> windows::core::Result<GraphicsCaptureItem> {
    let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
    unsafe { interop.CreateForMonitor(display.monitor) }
}

fn winrt_device(gpu: &GpuDevice) -> windows::core::Result<IDirect3DDevice> {
    let dxgi: IDXGIDevice = gpu.device.cast()?;
    unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi) }?.cast()
}

fn unpack(buffer: Direct3D11CaptureFrame) -> windows::core::Result<Frame> {
    let access: IDirect3DDxgiInterfaceAccess = buffer.Surface()?.cast()?;
    let texture = unsafe { access.GetInterface()? };
    // Windows counts time in ticks of 100 nanoseconds.
    let ticks = buffer.SystemRelativeTime()?.ticks().unsigned_abs();
    Ok(Frame {
        texture,
        timestamp: Duration::from_nanos(ticks * 100),
        buffer,
    })
}

#[cfg(test)]
mod tests {
    use shadowcut_platform::ComGuard;

    use super::*;

    /// Windows unloads its capture library after the last thread with COM ends,
    /// and the program crashed when it captured again.
    #[test]
    fn capture_survives_the_end_of_all_threads_with_com() {
        for _ in 0..3 {
            let asked = std::thread::spawn(|| {
                let _com = ComGuard::new();
                is_supported().unwrap()
            });
            asked.join().unwrap();
        }
    }
}
