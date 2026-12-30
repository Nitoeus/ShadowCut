use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use shadowcut_platform::{During, keep_com_loaded};
use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Graphics::Capture::{
    Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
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
const PIXEL_FORMAT: DirectXPixelFormat = DirectXPixelFormat::B8G8R8A8UIntNormalized;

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

/// Hands frames on, and keeps the buffers as large as the monitor.
struct Receiver<F> {
    device: IDirect3DDevice,
    buffers: i32,
    size: SizeInt32,
    on_frame: F,
}

// SAFETY: the D3D11 device behind this one is created with multithread
// protection, and the object itself belongs to no thread.
unsafe impl<F: Send> Send for Receiver<F> {}

impl<F: FnMut(Frame)> Receiver<F> {
    fn receive(&mut self, pool: &Direct3D11CaptureFramePool) -> windows::core::Result<()> {
        let buffer = pool.TryGetNextFrame()?;
        let size = buffer.ContentSize()?;
        if size == self.size {
            (self.on_frame)(unpack(buffer)?);
            return Ok(());
        }
        // The resolution changed, but this frame still has the old size and
        // would be cut off or partly empty. The next one fits again.
        buffer.Close()?;
        pool.Recreate(&self.device, PIXEL_FORMAT, self.buffers, size)?;
        self.size = size;
        Ok(())
    }
}

/// Captures a monitor until dropped.
pub struct CaptureSession {
    item: GraphicsCaptureItem,
    session: GraphicsCaptureSession,
    pool: Direct3D11CaptureFramePool,
    frame_arrived: i64,
    closed: i64,
    has_monitor: Arc<AtomicBool>,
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
        let size = item.Size().during("read the monitor size")?;
        let buffers = SPARE_FRAMES + options.held_frames as i32;
        let pool =
            Direct3D11CaptureFramePool::CreateFreeThreaded(&device, PIXEL_FORMAT, buffers, size)
                .during("create the capture buffer")?;

        let receiver = Mutex::new(Receiver {
            device,
            buffers,
            size,
            on_frame,
        });
        let handler =
            TypedEventHandler::<Direct3D11CaptureFramePool, IInspectable>::new(move |pool, _| {
                let Some(pool) = pool.as_ref() else {
                    return Ok(());
                };
                // Taking the frame under the lock keeps frames in order.
                let mut receiver = receiver.lock().unwrap_or_else(PoisonError::into_inner);
                receiver.receive(pool)
            });
        let frame_arrived = pool
            .FrameArrived(&handler)
            .during("listen for captured frames")?;
        let has_monitor = Arc::new(AtomicBool::new(true));
        let closed = watch_monitor(&item, &has_monitor).during("listen for the monitor's end")?;
        let session = pool
            .CreateCaptureSession(&item)
            .during("create the capture session")?;
        let capture = Self {
            item,
            session,
            pool,
            frame_arrived,
            closed,
            has_monitor,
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

    /// Turns false when the monitor is gone, after which no frame comes anymore.
    pub fn is_running(&self) -> bool {
        self.has_monitor.load(Ordering::Relaxed)
    }
}

impl Drop for CaptureSession {
    fn drop(&mut self) {
        // Nothing useful can be done if Windows already closed the session.
        let _ = self.item.RemoveClosed(self.closed);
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

/// Clears the flag when Windows ends the capture, because the monitor was
/// unplugged or turned off.
fn watch_monitor(
    item: &GraphicsCaptureItem,
    has_monitor: &Arc<AtomicBool>,
) -> windows::core::Result<i64> {
    let has_monitor = Arc::clone(has_monitor);
    item.Closed(
        &TypedEventHandler::<GraphicsCaptureItem, IInspectable>::new(move |_, _| {
            has_monitor.store(false, Ordering::Relaxed);
            Ok(())
        }),
    )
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
