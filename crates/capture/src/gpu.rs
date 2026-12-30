use shadowcut_platform::During;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_SDK_VERSION,
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Multithread,
};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIAdapter1, IDXGIFactory1};
use windows::core::Interface;

use crate::display::Display;
use crate::error::Result;

/// The number of NVIDIA among the makers of graphics cards.
const NVIDIA: u32 = 0x10DE;

/// The D3D11 device shared by capture and encoding, so frames never leave the GPU.
#[derive(Clone, Debug)]
pub struct GpuDevice {
    pub device: ID3D11Device,
    pub context: ID3D11DeviceContext,
}

impl GpuDevice {
    /// Opens the graphics card that encodes the picture of `display`.
    pub fn for_display(display: &Display) -> Result<Self> {
        let adapter = encoding_adapter(&display.adapter)?;
        let mut device = None;
        let mut context = None;
        unsafe {
            D3D11CreateDevice(
                &adapter,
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

fn encoding_adapter(own: &IDXGIAdapter1) -> Result<IDXGIAdapter1> {
    let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }.during("list graphics cards")?;
    // The list ends with DXGI_ERROR_NOT_FOUND.
    let all = (0..).map_while(|index| unsafe { factory.EnumAdapters1(index) }.ok());
    // A card that does not tell its maker is not chosen.
    let vendor =
        |adapter: &IDXGIAdapter1| unsafe { adapter.GetDesc1() }.map_or(0, |desc| desc.VendorId);
    Ok(pick_encoder(own.clone(), all, vendor))
}

/// Takes the card of the monitor if it has the encoder, which only those from
/// NVIDIA do. Screens of laptops often belong to the graphics of the processor.
/// Windows then copies the captured frames to the other card.
fn pick_encoder<A>(own: A, mut all: impl Iterator<Item = A>, vendor: impl Fn(&A) -> u32) -> A {
    let is_nvidia = |card: &A| vendor(card) == NVIDIA;
    if is_nvidia(&own) {
        return own;
    }
    all.find(is_nvidia).unwrap_or(own)
}

#[cfg(test)]
mod tests {
    use super::*;

    const AMD: u32 = 0x1002;
    const INTEL: u32 = 0x8086;

    /// Cards are pairs of their maker and a number.
    fn picked(own: (u32, u8), all: &[(u32, u8)]) -> u8 {
        pick_encoder(own, all.iter().copied(), |card| card.0).1
    }

    #[test]
    fn records_with_the_card_of_the_monitor_if_it_can_encode() {
        let all = [(NVIDIA, 1), (NVIDIA, 2)];
        assert_eq!(picked((NVIDIA, 2), &all), 2);
        assert_eq!(picked((NVIDIA, 1), &[(NVIDIA, 1)]), 1);
    }

    #[test]
    fn finds_the_encoder_of_a_laptop() {
        let all = [(INTEL, 1), (NVIDIA, 2), (NVIDIA, 3)];
        assert_eq!(picked((INTEL, 1), &all), 2);
    }

    #[test]
    fn stays_with_the_only_card() {
        assert_eq!(picked((AMD, 1), &[(AMD, 1)]), 1);
        assert_eq!(picked((INTEL, 1), &[(INTEL, 1), (AMD, 2)]), 1);
    }
}
