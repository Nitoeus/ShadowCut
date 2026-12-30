use std::collections::VecDeque;

use shadowcut_platform::During;
use windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_RENDER_TARGET_VIEW_DESC, D3D11_RENDER_TARGET_VIEW_DESC_0, D3D11_RTV_DIMENSION_TEXTURE2D,
    D3D11_TEX2D_RTV, D3D11_TEXTURE2D_DESC, D3D11_VIEWPORT, ID3D11Buffer, ID3D11Device,
    ID3D11DeviceContext, ID3D11PixelShader, ID3D11RenderTargetView, ID3D11SamplerState,
    ID3D11ShaderResourceView, ID3D11Texture2D, ID3D11VertexShader,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT, DXGI_FORMAT_R8_UNORM, DXGI_FORMAT_R8G8_UNORM,
};
use windows::core::s;

use crate::drawing::{
    constant_buffer, fitting_viewport, full_screen_shader, linear_sampler, pixel_shader, viewport,
};
use crate::error::Result;
use crate::gpu_frames::GpuFrame;

const SHADERS: &str = include_str!("color_converter.hlsl");
/// Views kept for the textures that capture and encoding cycle through.
const MAX_CACHED_VIEWS: usize = 16;
/// Black in limited range.
const BLACK_LUMA: [f32; 4] = [16.0 / 255.0; 4];
const BLACK_CHROMA: [f32; 4] = [128.0 / 255.0; 4];

/// Scales captured frames and converts them to NV12 on the GPU.
///
/// Conversions are only queued until [`submit`](Self::submit), so that several
/// frames interrupt a running game just once.
pub struct ColorConverter {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    vertex_shader: ID3D11VertexShader,
    luma: Pass,
    chroma: Pass,
    layout: ID3D11Buffer,
    sampler: ID3D11SamplerState,
    sources: ViewCache<ID3D11ShaderResourceView>,
    /// Width and height of the converted frames.
    size: (u32, u32),
    /// Width and height of the captured frame before.
    source_size: (u32, u32),
}

// SAFETY: the D3D11 device is created with multithread protection, and `&mut`
// keeps the converter itself on one thread at a time.
unsafe impl Send for ColorConverter {}

/// Fills one plane of the NV12 output.
struct Pass {
    shader: ID3D11PixelShader,
    format: DXGI_FORMAT,
    viewport: D3D11_VIEWPORT,
    /// The color around the picture, if it does not fill the frame.
    bars: Option<[f32; 4]>,
    targets: ViewCache<ID3D11RenderTargetView>,
}

/// Matches the constant buffer in the shader file.
#[repr(C)]
struct Layout {
    half_pixel: f32,
    unused: [f32; 3],
}

impl Layout {
    /// `width` is that of the picture in the converted frame.
    fn new(width: f32) -> Self {
        Self {
            half_pixel: 0.5 / width,
            unused: [0.0; 3],
        }
    }
}

impl ColorConverter {
    /// Prepares conversion to frames of `width` by `height` pixels.
    pub fn new(
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
        width: u32,
        height: u32,
    ) -> Result<Self> {
        Ok(Self {
            vertex_shader: full_screen_shader(device)?,
            luma: Pass::luma(device, width, height)?,
            chroma: Pass::chroma(device, width, height)?,
            layout: constant_buffer(device, &Layout::new(width as f32))?,
            sampler: linear_sampler(device)?,
            sources: ViewCache::new(),
            size: (width, height),
            source_size: (width, height),
            device: device.clone(),
            context: context.clone(),
        })
    }

    pub fn convert(&mut self, source: &ID3D11Texture2D, target: &GpuFrame) -> Result<()> {
        self.convert_texture(source, &target.texture())
    }

    /// Sends all queued conversions to the graphics card.
    pub fn submit(&self) {
        unsafe { self.context.Flush() };
    }

    /// Shows a whole picture in its own shape when the resolution of the monitor
    /// changes, because frames keep their size until the end.
    fn fit(&mut self, picture: (u32, u32)) -> Result<()> {
        // Every pixel of the chroma plane belongs to two by two of the other.
        let chroma = fitting_viewport(picture, (self.size.0 / 2, self.size.1 / 2));
        let luma = D3D11_VIEWPORT {
            TopLeftX: chroma.TopLeftX * 2.0,
            TopLeftY: chroma.TopLeftY * 2.0,
            Width: chroma.Width * 2.0,
            Height: chroma.Height * 2.0,
            ..chroma
        };
        let has_bars = luma != viewport(self.size.0, self.size.1);
        self.layout = constant_buffer(&self.device, &Layout::new(luma.Width))?;
        (self.luma.viewport, self.chroma.viewport) = (luma, chroma);
        self.luma.bars = has_bars.then_some(BLACK_LUMA);
        self.chroma.bars = has_bars.then_some(BLACK_CHROMA);
        // The views would keep frames of the old size in video memory.
        self.sources = ViewCache::new();
        self.source_size = picture;
        Ok(())
    }

    fn convert_texture(
        &mut self,
        source: &ID3D11Texture2D,
        target: &ID3D11Texture2D,
    ) -> Result<()> {
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        unsafe { source.GetDesc(&mut desc) };
        if (desc.Width, desc.Height) != self.source_size {
            self.fit((desc.Width, desc.Height))?;
        }
        let device = &self.device;
        let source = self.sources.get_or_create(source, || {
            let mut view = None;
            unsafe { device.CreateShaderResourceView(source, None, Some(&mut view)) }?;
            Ok(view.expect("a successful call returns a view"))
        });
        let source = source.during("read a captured frame")?;
        let context = &self.context;
        unsafe {
            context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            context.VSSetShader(&self.vertex_shader, None);
            context.PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
            context.PSSetConstantBuffers(0, Some(&[Some(self.layout.clone())]));
            context.PSSetShaderResources(0, Some(&[Some(source)]));
        }
        self.luma.draw(device, context, target)?;
        self.chroma.draw(device, context, target)?;
        // Textures must be unbound before capture and the encoder use them again.
        unsafe {
            context.OMSetRenderTargets(None, None);
            context.PSSetShaderResources(0, Some(&[None]));
        }
        Ok(())
    }
}

impl Pass {
    fn luma(device: &ID3D11Device, width: u32, height: u32) -> Result<Self> {
        let shader = pixel_shader(device, SHADERS, s!("luma"))?;
        Ok(Self::new(shader, DXGI_FORMAT_R8_UNORM, width, height))
    }

    fn chroma(device: &ID3D11Device, width: u32, height: u32) -> Result<Self> {
        let shader = pixel_shader(device, SHADERS, s!("chroma"))?;
        Ok(Self::new(
            shader,
            DXGI_FORMAT_R8G8_UNORM,
            width / 2,
            height / 2,
        ))
    }

    fn new(shader: ID3D11PixelShader, format: DXGI_FORMAT, width: u32, height: u32) -> Self {
        Self {
            shader,
            format,
            viewport: viewport(width, height),
            bars: None,
            targets: ViewCache::new(),
        }
    }

    fn draw(
        &mut self,
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
        target: &ID3D11Texture2D,
    ) -> Result<()> {
        // The view's format selects the plane of the NV12 texture.
        let desc = D3D11_RENDER_TARGET_VIEW_DESC {
            Format: self.format,
            ViewDimension: D3D11_RTV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_RENDER_TARGET_VIEW_DESC_0 {
                Texture2D: D3D11_TEX2D_RTV { MipSlice: 0 },
            },
        };
        let view = self.targets.get_or_create(target, || {
            let mut view = None;
            unsafe { device.CreateRenderTargetView(target, Some(&desc), Some(&mut view)) }?;
            Ok(view.expect("a successful call returns a view"))
        });
        let view = view.during("write a converted frame")?;
        if let Some(color) = &self.bars {
            unsafe { context.ClearRenderTargetView(&view, color) };
        }
        unsafe {
            context.OMSetRenderTargets(Some(&[Some(view)]), None);
            context.RSSetViewports(Some(&[self.viewport]));
            context.PSSetShader(&self.shader, None);
            context.Draw(3, 0);
        }
        Ok(())
    }
}

/// Remembers the view of each texture, because creating one per frame is slow.
struct ViewCache<V>(VecDeque<(ID3D11Texture2D, V)>);

impl<V: Clone> ViewCache<V> {
    fn new() -> Self {
        Self(VecDeque::with_capacity(MAX_CACHED_VIEWS))
    }

    fn get_or_create(
        &mut self,
        texture: &ID3D11Texture2D,
        create: impl FnOnce() -> windows::core::Result<V>,
    ) -> windows::core::Result<V> {
        if let Some((_, view)) = self.0.iter().find(|(known, _)| known == texture) {
            return Ok(view.clone());
        }
        let view = create()?;
        if self.0.len() == MAX_CACHED_VIEWS {
            self.0.pop_front();
        }
        self.0.push_back((texture.clone(), view.clone()));
        Ok(view)
    }
}

#[cfg(test)]
mod tests {
    use windows::Win32::Graphics::Direct3D11::{
        D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_CPU_ACCESS_READ,
        D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_SUBRESOURCE_DATA, D3D11_TEXTURE2D_DESC,
        D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING,
    };
    use windows::Win32::Graphics::Dxgi::Common::{
        DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_NV12, DXGI_SAMPLE_DESC,
    };

    use super::*;
    use crate::drawing::testing::software_device;

    const SIZE: usize = 16;

    fn texture(
        device: &ID3D11Device,
        change: impl FnOnce(&mut D3D11_TEXTURE2D_DESC),
        pixels: Option<&[[u8; 4]]>,
    ) -> ID3D11Texture2D {
        let mut desc = D3D11_TEXTURE2D_DESC {
            Width: SIZE as u32,
            Height: SIZE as u32,
            MipLevels: 1,
            ArraySize: 1,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            ..Default::default()
        };
        change(&mut desc);
        let data = pixels.map(|pixels| D3D11_SUBRESOURCE_DATA {
            pSysMem: pixels.as_ptr().cast(),
            SysMemPitch: desc.Width * 4,
            SysMemSlicePitch: 0,
        });
        let mut texture = None;
        unsafe {
            device.CreateTexture2D(
                &desc,
                data.as_ref().map(std::ptr::from_ref),
                Some(&mut texture),
            )
        }
        .unwrap();
        texture.unwrap()
    }

    /// Converts BGRA pixels and returns the luma rows and the chroma pairs.
    fn convert(pixels: &[[u8; 4]]) -> (Vec<u8>, Vec<[u8; 2]>) {
        convert_all(&[pixels])
    }

    /// Converts pictures into the same frame, one after the other. They all are
    /// as wide as it is, but may have fewer or more rows.
    fn convert_all(pictures: &[&[[u8; 4]]]) -> (Vec<u8>, Vec<[u8; 2]>) {
        let (device, context) = software_device();
        let nv12 = |desc: &mut D3D11_TEXTURE2D_DESC| {
            desc.Format = DXGI_FORMAT_NV12;
            desc.BindFlags = D3D11_BIND_RENDER_TARGET.0 as u32;
        };
        let readable = |desc: &mut D3D11_TEXTURE2D_DESC| {
            desc.Format = DXGI_FORMAT_NV12;
            desc.Usage = D3D11_USAGE_STAGING;
            desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        };
        let target = texture(&device, nv12, None);
        let copy = texture(&device, readable, None);
        let (width, height) = (SIZE as u32, SIZE as u32);
        let mut converter = ColorConverter::new(&device, &context, width, height).unwrap();
        for pixels in pictures {
            let bgra = |desc: &mut D3D11_TEXTURE2D_DESC| {
                desc.Format = DXGI_FORMAT_B8G8R8A8_UNORM;
                desc.BindFlags = D3D11_BIND_SHADER_RESOURCE.0 as u32;
                desc.Height = (pixels.len() / SIZE) as u32;
            };
            let source = texture(&device, bgra, Some(pixels));
            converter.convert_texture(&source, &target).unwrap();
        }

        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        unsafe {
            context.CopyResource(&copy, &target);
            context
                .Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                .unwrap();
        }
        let pitch = mapped.RowPitch as usize;
        // SAFETY: a mapped NV12 texture holds one and a half planes of rows.
        let bytes =
            unsafe { std::slice::from_raw_parts(mapped.pData.cast::<u8>(), pitch * SIZE * 3 / 2) };
        let row = |index: usize| &bytes[index * pitch..][..SIZE];
        let luma = (0..SIZE).flat_map(|y| row(y).to_vec()).collect();
        let chroma = (SIZE..SIZE * 3 / 2)
            .flat_map(|y| {
                row(y)
                    .chunks(2)
                    .map(|uv| [uv[0], uv[1]])
                    .collect::<Vec<_>>()
            })
            .collect();
        (luma, chroma)
    }

    fn close(actual: u8, expected: u8) -> bool {
        actual.abs_diff(expected) <= 1
    }

    #[test]
    fn matches_the_bt709_reference_colors() {
        // BGRA input and the published 8-bit BT.709 values.
        let references = [
            ([0, 0, 0, 255], [16, 128, 128]),
            ([255, 255, 255, 255], [235, 128, 128]),
            ([0, 0, 255, 255], [63, 102, 240]),
            ([0, 255, 0, 255], [173, 42, 26]),
            ([255, 0, 0, 255], [32, 240, 118]),
        ];
        for (bgra, [y, u, v]) in references {
            let (luma, chroma) = convert(&[bgra; SIZE * SIZE]);
            assert!(
                luma.iter().all(|&value| close(value, y)),
                "{bgra:?} {luma:?}"
            );
            assert!(
                chroma.iter().all(|&[a, b]| close(a, u) && close(b, v)),
                "{bgra:?} {chroma:?}"
            );
        }
    }

    #[test]
    fn keeps_edges_sharp_and_in_place() {
        // The left half is black and the right half is white.
        let pixels: Vec<[u8; 4]> = (0..SIZE * SIZE)
            .map(|index| [if index % SIZE < SIZE / 2 { 0 } else { 255 }; 4])
            .collect();
        let (luma, _) = convert(&pixels);
        for row in luma.chunks(SIZE) {
            assert!(row[..SIZE / 2].iter().all(|&value| close(value, 16)));
            assert!(row[SIZE / 2..].iter().all(|&value| close(value, 235)));
        }
    }

    #[test]
    fn keeps_the_shape_when_the_monitor_changes() {
        let (white, red) = ([255; 4], [0, 0, 255, 255]);
        let (full, wide) = ([white; SIZE * SIZE], [red; SIZE * SIZE / 2]);
        let rows = |pictures: &[&[[u8; 4]]]| {
            let (luma, chroma) = convert_all(pictures);
            // One pixel tells the color of its whole row here.
            assert!(
                luma.chunks(SIZE)
                    .all(|row| row.iter().all(|&y| y == row[0]))
            );
            let chroma = chroma.into_iter().step_by(SIZE / 2);
            let luma = luma.into_iter().step_by(SIZE * 2);
            luma.zip(chroma)
                .map(|(y, [u, v])| [y, u, v])
                .collect::<Vec<_>>()
        };
        // Nothing is left of the picture before around the smaller one.
        let after = rows(&[&full, &wide]);
        for (pair, color) in after.iter().enumerate() {
            let expected = if (2..6).contains(&pair) {
                [63, 102, 240]
            } else {
                [16, 128, 128]
            };
            let matches = color.iter().zip(expected).all(|(&a, b)| close(a, b));
            assert!(matches, "{after:?}");
        }
        // The bars go away again.
        let back = rows(&[&wide, &full]);
        assert!(back.iter().all(|&[y, ..]| close(y, 235)), "{back:?}");
    }
}
