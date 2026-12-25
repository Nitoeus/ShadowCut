use shadowcut_platform::During;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_SDK_VERSION,
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Multithread,
};
use windows::core::Interface;

use crate::display::Display;
use crate::error::Result;

/// The D3D11 device shared by capture and encoding, so frames never leave the GPU.
#[derive(Clone, Debug)]
pub struct GpuDevice {
    pub device: ID3D11Device,
    pub context: ID3D11DeviceContext,
}

impl GpuDevice {
    /// Opens the graphics card that drives `display`.
    pub fn for_display(display: &Display) -> Result<Self> {
        let mut device = None;
        let mut context = None;
        unsafe {
            D3D11CreateDevice(
                &display.adapter,
                D3D_DRIVER_TYPE_UNKNOWN,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
        }
        .during("open the graphics card")?;

        let device: ID3D11Device = device.expect("a successful call returns a device");
        let context = context.expect("a successful call returns a context");

        // Capture callbacks and the encoder use the device from different threads.
        let multithread: ID3D11Multithread =
            device.cast().during("enable multithreaded GPU access")?;
        let _was_protected = unsafe { multithread.SetMultithreadProtected(true) };

        Ok(Self { device, context })
    }
}
