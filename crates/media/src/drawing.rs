//! What everything that draws with shaders needs.

use std::ffi::c_void;

use shadowcut_platform::{During, ShaderCode};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_CONSTANT_BUFFER, D3D11_BUFFER_DESC, D3D11_COMPARISON_NEVER,
    D3D11_FILTER_MIN_MAG_MIP_LINEAR, D3D11_SAMPLER_DESC, D3D11_SUBRESOURCE_DATA,
    D3D11_TEXTURE_ADDRESS_CLAMP, D3D11_USAGE_IMMUTABLE, D3D11_VIEWPORT, ID3D11Buffer, ID3D11Device,
    ID3D11DeviceContext, ID3D11Multithread, ID3D11PixelShader, ID3D11SamplerState,
    ID3D11VertexShader,
};
use windows::core::{Interface, PCSTR, s};

use crate::area::Area;
use crate::error::Result;

/// Belongs in front of every shader file that uses `Corner`.
const FULL_SCREEN: &str = include_str!("full_screen.hlsl");

/// Keeps other threads away from a shared device until dropped, because what
/// is set up for drawing belongs to the device and not to a thread.
pub(crate) struct Exclusive(ID3D11Multithread);

impl Exclusive {
    pub fn new(context: &ID3D11DeviceContext) -> Result<Self> {
        let device: ID3D11Multithread = context.cast().during("share the graphics card")?;
        unsafe { device.Enter() };
        Ok(Self(device))
    }
}

impl Drop for Exclusive {
    fn drop(&mut self) {
        unsafe { self.0.Leave() };
    }
}

/// Runs a pixel shader once for every pixel of the target.
pub(crate) fn full_screen_shader(device: &ID3D11Device) -> Result<ID3D11VertexShader> {
    let code = ShaderCode::compile(FULL_SCREEN, s!("full_screen"), s!("vs_5_0"))?;
    let mut shader = None;
    unsafe { device.CreateVertexShader(code.bytes(), None, Some(&mut shader)) }
        .during("prepare a shader")?;
    Ok(shader.expect("a successful call returns a shader"))
}

/// Compiles the function `entry` of a shader file.
pub(crate) fn pixel_shader(
    device: &ID3D11Device,
    source: &str,
    entry: PCSTR,
) -> Result<ID3D11PixelShader> {
    let code = ShaderCode::compile(&format!("{FULL_SCREEN}{source}"), entry, s!("ps_5_0"))?;
    let mut shader = None;
    unsafe { device.CreatePixelShader(code.bytes(), None, Some(&mut shader)) }
        .during("prepare a shader")?;
    Ok(shader.expect("a successful call returns a shader"))
}

/// Blends neighboring pixels and repeats those at the edges.
pub(crate) fn linear_sampler(device: &ID3D11Device) -> Result<ID3D11SamplerState> {
    let desc = D3D11_SAMPLER_DESC {
        Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
        AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
        AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
        AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
        ComparisonFunc: D3D11_COMPARISON_NEVER,
        ..Default::default()
    };
    let mut sampler = None;
    unsafe { device.CreateSamplerState(&desc, Some(&mut sampler)) }.during("prepare a shader")?;
    Ok(sampler.expect("a successful call returns a sampler"))
}

/// Hands fixed values to a shader. `T` must match its constant buffer, so it is
/// `repr(C)` and a multiple of 16 bytes long.
pub(crate) fn constant_buffer<T>(device: &ID3D11Device, values: &T) -> Result<ID3D11Buffer> {
    let desc = D3D11_BUFFER_DESC {
        ByteWidth: size_of::<T>() as u32,
        Usage: D3D11_USAGE_IMMUTABLE,
        BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
        ..Default::default()
    };
    let data = D3D11_SUBRESOURCE_DATA {
        pSysMem: std::ptr::from_ref(values).cast::<c_void>(),
        ..Default::default()
    };
    let mut buffer = None;
    unsafe { device.CreateBuffer(&desc, Some(&data), Some(&mut buffer)) }
        .during("prepare a shader")?;
    Ok(buffer.expect("a successful call returns a buffer"))
}

pub(crate) fn viewport(width: u32, height: u32) -> D3D11_VIEWPORT {
    D3D11_VIEWPORT {
        Width: width as f32,
        Height: height as f32,
        MaxDepth: 1.0,
        ..Default::default()
    }
}

/// The middle part of a frame that shows a whole picture in its own shape.
pub(crate) fn fitting_viewport(picture: (u32, u32), frame: (u32, u32)) -> D3D11_VIEWPORT {
    let area = Area::fitting(picture, frame);
    let middle = |length: u32, share: f32| {
        let shown = (length as f32 / share).round();
        (((length as f32 - shown) / 2.0).floor(), shown)
    };
    let (left, width) = middle(frame.0, area.width);
    let (top, height) = middle(frame.1, area.height);
    D3D11_VIEWPORT {
        TopLeftX: left,
        TopLeftY: top,
        Width: width,
        Height: height,
        MaxDepth: 1.0,
        ..Default::default()
    }
}

#[cfg(test)]
pub(crate) mod testing {
    use windows::Win32::Foundation::HMODULE;
    use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_WARP;
    use windows::Win32::Graphics::Direct3D11::{
        D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device,
        ID3D11DeviceContext,
    };

    /// Windows' software renderer, so the tests run without a graphics card.
    pub fn software_device() -> (ID3D11Device, ID3D11DeviceContext) {
        let (mut device, mut context) = (None, None);
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_WARP,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
        }
        .unwrap();
        (device.unwrap(), context.unwrap())
    }
}
