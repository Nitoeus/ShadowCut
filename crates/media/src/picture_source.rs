use shadowcut_platform::During;
use windows::Win32::Graphics::Direct3D::{
    D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, D3D_SRV_DIMENSION_TEXTURE2D,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_SHADER_RESOURCE, D3D11_BOX, D3D11_SHADER_RESOURCE_VIEW_DESC,
    D3D11_SHADER_RESOURCE_VIEW_DESC_0, D3D11_TEX2D_SRV, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
    ID3D11Buffer, ID3D11Device, ID3D11DeviceContext, ID3D11PixelShader, ID3D11RenderTargetView,
    ID3D11SamplerState, ID3D11ShaderResourceView, ID3D11Texture2D, ID3D11VertexShader,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT, DXGI_FORMAT_NV12, DXGI_FORMAT_R8_UNORM, DXGI_FORMAT_R8G8_UNORM, DXGI_SAMPLE_DESC,
};

use crate::area::Area;
use crate::drawing::{constant_buffer, full_screen_shader, linear_sampler, viewport};
use crate::error::Result;
use crate::look::Look;
use crate::video_decoder::DecodedFrame;

/// Belongs to every shader that draws from a [`PictureSource`].
pub(crate) const SHADERS: &str = include_str!("picture_reader.hlsl");
/// More would hardly be visible.
const MOST_SAMPLES: u32 = 8;

/// Holds a decoded picture where shaders can read it, and draws parts of it.
pub(crate) struct PictureSource {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    vertex_shader: ID3D11VertexShader,
    sampler: ID3D11SamplerState,
    picture: Option<LoadedPicture>,
    layout: Option<(Layout, ID3D11Buffer)>,
}

/// Shaders cannot read the decoder's own textures.
struct LoadedPicture {
    size: (u32, u32),
    texture: ID3D11Texture2D,
    planes: [Option<ID3D11ShaderResourceView>; 2],
}

/// Matches the constant buffer in the shader file.
#[repr(C)]
#[derive(Clone, Copy, PartialEq)]
struct Layout {
    origin: [f32; 2],
    size: [f32; 2],
    pixel: [f32; 2],
    samples: u32,
    target_shift: f32,
    across: [f32; 3],
    source_shift: f32,
    down: [f32; 3],
    light: f32,
    colors: [f32; 4],
}

impl PictureSource {
    pub fn new(device: &ID3D11Device, context: &ID3D11DeviceContext) -> Result<Self> {
        Ok(Self {
            vertex_shader: full_screen_shader(device)?,
            sampler: linear_sampler(device)?,
            device: device.clone(),
            context: context.clone(),
            picture: None,
            layout: None,
        })
    }

    pub fn load(&mut self, frame: &DecodedFrame) -> Result<()> {
        let (texture, layer) = frame.texture();
        let size = frame.stored_size();
        let target = self.prepare(size)?;
        copy_picture(&self.context, &texture, layer, &target, size);
        Ok(())
    }

    /// The texture for a picture of this size.
    pub fn prepare(&mut self, size: (u32, u32)) -> Result<ID3D11Texture2D> {
        if let Some(picture) = &self.picture
            && picture.size == size
        {
            return Ok(picture.texture.clone());
        }
        let texture = texture(&self.device, size, DXGI_FORMAT_NV12, |desc| {
            desc.BindFlags = D3D11_BIND_SHADER_RESOURCE.0 as u32;
        })?;
        self.picture = Some(LoadedPicture {
            size,
            planes: [
                Some(plane(&self.device, &texture, DXGI_FORMAT_R8_UNORM)?),
                Some(plane(&self.device, &texture, DXGI_FORMAT_R8G8_UNORM)?),
            ],
            texture: texture.clone(),
        });
        Ok(texture)
    }

    /// Fills all targets with a part of the picture. Each one comes with its
    /// shader and its size, and `size` is the one of the complete new picture.
    pub fn draw(
        &mut self,
        (area, look): (Area, Look),
        size: (u32, u32),
        targets: &[(&ID3D11PixelShader, &ID3D11RenderTargetView, (u32, u32))],
    ) -> Result<()> {
        let Some(picture) = &self.picture else {
            return Ok(());
        };
        let planes = picture.planes.clone();
        let layout = self.layout_buffer(Layout::new(area, look, picture.size, size))?;
        let context = &self.context;
        unsafe {
            context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            context.VSSetShader(&self.vertex_shader, None);
            context.PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
            context.PSSetConstantBuffers(0, Some(&[Some(layout)]));
            context.PSSetShaderResources(0, Some(&planes));
            for &(shader, view, (width, height)) in targets {
                context.OMSetRenderTargets(Some(&[Some(view.clone())]), None);
                context.RSSetViewports(Some(&[viewport(width, height)]));
                context.PSSetShader(shader, None);
                context.Draw(3, 0);
            }
            // The next picture is copied to the texture that was just read.
            context.PSSetShaderResources(0, Some(&[None, None]));
            context.OMSetRenderTargets(None, None);
        }
        Ok(())
    }

    /// Most pictures in a row have the same layout.
    fn layout_buffer(&mut self, layout: Layout) -> Result<ID3D11Buffer> {
        if let Some((known, buffer)) = &self.layout
            && *known == layout
        {
            return Ok(buffer.clone());
        }
        let buffer = constant_buffer(&self.device, &layout)?;
        self.layout = Some((layout, buffer.clone()));
        Ok(buffer)
    }
}

impl Layout {
    fn new(area: Area, look: Look, source: (u32, u32), target: (u32, u32)) -> Self {
        let pixel = [area.width / target.0 as f32, area.height / target.1 as f32];
        let turned = look.turned(source);
        // One sample already blends two source pixels in each direction.
        let shrinks_by = (pixel[0] * turned.0 as f32).max(pixel[1] * turned.1 as f32);
        let [across, down] = look.rows();
        Self {
            origin: [area.x, area.y],
            size: [area.width, area.height],
            pixel,
            samples: ((shrinks_by / 2.0).ceil() as u32).clamp(1, MOST_SAMPLES),
            target_shift: -0.5 * pixel[0],
            across,
            source_shift: 0.5 / source.0 as f32,
            down,
            light: look.light,
            colors: look.color_factors(),
        }
    }
}

/// Copies without the padding that decoders add.
pub(crate) fn copy_picture(
    context: &ID3D11DeviceContext,
    from: &ID3D11Texture2D,
    layer: u32,
    to: &ID3D11Texture2D,
    (width, height): (u32, u32),
) {
    let picture = D3D11_BOX {
        left: 0,
        top: 0,
        front: 0,
        right: width,
        bottom: height,
        back: 1,
    };
    unsafe { context.CopySubresourceRegion(to, 0, 0, 0, 0, from, layer, Some(&picture)) };
}

pub(crate) fn texture(
    device: &ID3D11Device,
    (width, height): (u32, u32),
    format: DXGI_FORMAT,
    change: impl FnOnce(&mut D3D11_TEXTURE2D_DESC),
) -> Result<ID3D11Texture2D> {
    let mut desc = D3D11_TEXTURE2D_DESC {
        Width: width,
        Height: height,
        MipLevels: 1,
        ArraySize: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_DEFAULT,
        ..Default::default()
    };
    change(&mut desc);
    let mut texture = None;
    unsafe { device.CreateTexture2D(&desc, None, Some(&mut texture)) }
        .during("prepare the preview")?;
    Ok(texture.expect("a successful call returns a texture"))
}

/// The view's format selects the plane of the NV12 texture.
fn plane(
    device: &ID3D11Device,
    texture: &ID3D11Texture2D,
    format: DXGI_FORMAT,
) -> Result<ID3D11ShaderResourceView> {
    let desc = D3D11_SHADER_RESOURCE_VIEW_DESC {
        Format: format,
        ViewDimension: D3D_SRV_DIMENSION_TEXTURE2D,
        Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 {
            Texture2D: D3D11_TEX2D_SRV {
                MostDetailedMip: 0,
                MipLevels: 1,
            },
        },
    };
    let mut view = None;
    unsafe { device.CreateShaderResourceView(texture, Some(&desc), Some(&mut view)) }
        .during("prepare the preview")?;
    Ok(view.expect("a successful call returns a view"))
}

#[cfg(test)]
pub(crate) mod testing {
    use windows::Win32::Graphics::Direct3D11::{
        D3D11_CPU_ACCESS_READ, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_SUBRESOURCE_DATA,
        D3D11_USAGE_STAGING,
    };

    use super::*;

    pub const SIZE: usize = 64;

    /// Fills the source with a picture that has one color per column.
    pub fn fill(source: &mut PictureSource, yuv: impl Fn(usize) -> [u8; 3]) {
        let mut bytes = Vec::new();
        for _ in 0..SIZE {
            bytes.extend((0..SIZE).map(|x| yuv(x)[0]));
        }
        for _ in 0..SIZE / 2 {
            bytes.extend((0..SIZE).map(|x| yuv(x / 2 * 2)[1 + x % 2]));
        }
        let target = source.prepare((SIZE as u32, SIZE as u32)).unwrap();
        let data = D3D11_SUBRESOURCE_DATA {
            pSysMem: bytes.as_ptr().cast(),
            SysMemPitch: SIZE as u32,
            SysMemSlicePitch: 0,
        };
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        unsafe { target.GetDesc(&mut desc) };
        let mut filled = None;
        unsafe {
            source
                .device
                .CreateTexture2D(&desc, Some(&data), Some(&mut filled))
        }
        .unwrap();
        unsafe { source.context.CopyResource(&target, &filled.unwrap()) };
    }

    /// Reads one row of the brightness and one of the color of an NV12 picture.
    pub fn read_rows(
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
        picture: &ID3D11Texture2D,
        size: usize,
    ) -> (Vec<u8>, Vec<u8>) {
        let readable = texture(
            device,
            (size as u32, size as u32),
            DXGI_FORMAT_NV12,
            |desc| {
                desc.Usage = D3D11_USAGE_STAGING;
                desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            },
        )
        .unwrap();
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        unsafe {
            context.CopyResource(&readable, picture);
            context
                .Map(&readable, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                .unwrap();
        }
        let pitch = mapped.RowPitch as usize;
        // SAFETY: a mapped NV12 texture holds one and a half planes of rows.
        let bytes =
            unsafe { std::slice::from_raw_parts(mapped.pData.cast::<u8>(), pitch * size * 3 / 2) };
        let row = |index: usize| bytes[index * pitch..][..size].to_vec();
        (row(size / 2), row(size + size / 4))
    }
}
