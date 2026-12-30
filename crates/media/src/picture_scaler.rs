use shadowcut_platform::During;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_RENDER_TARGET_VIEW_DESC, D3D11_RENDER_TARGET_VIEW_DESC_0, D3D11_RTV_DIMENSION_TEXTURE2D,
    D3D11_TEX2D_RTV, ID3D11Device, ID3D11DeviceContext, ID3D11PixelShader, ID3D11RenderTargetView,
    ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT, DXGI_FORMAT_R8_UNORM, DXGI_FORMAT_R8G8_UNORM,
};
use windows::core::s;

use crate::area::Area;
use crate::drawing::{Exclusive, pixel_shader};
use crate::error::Result;
use crate::gpu_frames::GpuFrame;
use crate::look::Look;
use crate::picture_source::{PictureSource, SHADERS, copy_picture};
use crate::video_decoder::DecodedFrame;

/// Brings decoded pictures to frames for the encoder, all on the GPU.
pub struct PictureScaler {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    source: PictureSource,
    luma: ID3D11PixelShader,
    chroma: ID3D11PixelShader,
    size: (u32, u32),
}

impl PictureScaler {
    /// Prepares frames of `size`.
    pub fn new(
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
        size: (u32, u32),
    ) -> Result<Self> {
        Ok(Self {
            source: PictureSource::new(device, context)?,
            luma: pixel_shader(device, SHADERS, s!("luma"))?,
            chroma: pixel_shader(device, SHADERS, s!("chroma"))?,
            device: device.clone(),
            context: context.clone(),
            size,
        })
    }

    /// Fills `target` with a part of the picture. A whole picture of the same
    /// size and look stays exactly as it is.
    pub fn write(
        &mut self,
        frame: &DecodedFrame,
        (area, look): (Area, Look),
        target: &GpuFrame,
    ) -> Result<()> {
        let _exclusive = Exclusive::new(&self.context)?;
        let look = look.after_turns(frame.turns());
        if area == Area::WHOLE && look == Look::default() && frame.stored_size() == self.size {
            let (texture, layer) = frame.texture();
            copy_picture(&self.context, &texture, layer, &target.texture(), self.size);
            return Ok(());
        }
        self.source.load(frame)?;
        self.draw((area, look), &target.texture())
    }

    fn draw(&mut self, part: (Area, Look), target: &ID3D11Texture2D) -> Result<()> {
        let luma = plane_target(&self.device, target, DXGI_FORMAT_R8_UNORM)?;
        let chroma = plane_target(&self.device, target, DXGI_FORMAT_R8G8_UNORM)?;
        let (width, height) = self.size;
        self.source.draw(
            part,
            self.size,
            &[
                (&self.luma, &luma, self.size),
                (&self.chroma, &chroma, (width / 2, height / 2)),
            ],
        )
    }
}

/// The view's format selects the plane of the NV12 texture.
fn plane_target(
    device: &ID3D11Device,
    texture: &ID3D11Texture2D,
    format: DXGI_FORMAT,
) -> Result<ID3D11RenderTargetView> {
    let desc = D3D11_RENDER_TARGET_VIEW_DESC {
        Format: format,
        ViewDimension: D3D11_RTV_DIMENSION_TEXTURE2D,
        Anonymous: D3D11_RENDER_TARGET_VIEW_DESC_0 {
            Texture2D: D3D11_TEX2D_RTV { MipSlice: 0 },
        },
    };
    let mut view = None;
    unsafe { device.CreateRenderTargetView(texture, Some(&desc), Some(&mut view)) }
        .during("write a new picture")?;
    Ok(view.expect("a successful call returns a view"))
}

#[cfg(test)]
mod tests {
    use windows::Win32::Graphics::Direct3D11::D3D11_BIND_RENDER_TARGET;
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_NV12;

    use super::*;
    use crate::drawing::testing::software_device;
    use crate::picture_source::testing::{SIZE, fill, read_rows};
    use crate::picture_source::texture;

    /// Scales a part of a picture with one color per column to `size`.
    fn scale(size: usize, area: Area, yuv: impl Fn(usize) -> [u8; 3]) -> (Vec<u8>, Vec<u8>) {
        scale_as(Look::default(), size, area, yuv)
    }

    fn scale_as(
        look: Look,
        size: usize,
        area: Area,
        yuv: impl Fn(usize) -> [u8; 3],
    ) -> (Vec<u8>, Vec<u8>) {
        let (device, context) = software_device();
        let shape = (size as u32, size as u32);
        let mut scaler = PictureScaler::new(&device, &context, shape).unwrap();
        fill(&mut scaler.source, yuv);
        let target = texture(&device, shape, DXGI_FORMAT_NV12, |desc| {
            desc.BindFlags = D3D11_BIND_RENDER_TARGET.0 as u32;
        })
        .unwrap();
        scaler.draw((area, look), &target).unwrap();
        read_rows(&device, &context, &target, size)
    }

    #[test]
    fn changes_nothing_at_the_original_size() {
        let color = |x: usize| [(16 + x * 3) as u8, (100 + x) as u8, (200 - x) as u8];
        let (luma, chroma) = scale(SIZE, Area::WHOLE, color);
        for x in 0..SIZE {
            assert!(luma[x].abs_diff(color(x)[0]) <= 1, "{x}: {luma:?}");
            let expected = color(x / 2 * 2)[1 + x % 2];
            assert!(chroma[x].abs_diff(expected) <= 1, "{x}: {chroma:?}");
        }
    }

    #[test]
    fn changes_both_planes() {
        let look = Look {
            is_mirrored: true,
            light: 0.5,
            ..Look::default()
        };
        let color = |x: usize| {
            if x < SIZE / 2 {
                [216, 28, 228]
            } else {
                [16, 128, 128]
            }
        };
        let (luma, chroma) = scale_as(look, SIZE, Area::WHOLE, color);
        assert_eq!((luma[4], chroma[4], chroma[5]), (16, 128, 128));
        let near = |value: u8, wanted: u8| value.abs_diff(wanted) <= 1;
        assert!(near(luma[SIZE - 4], 116), "{luma:?}");
        assert!(near(chroma[SIZE - 4], 78) && near(chroma[SIZE - 3], 178));
    }

    #[test]
    fn enlarges_the_chosen_part() {
        // Only the second quarter of the columns is white.
        let is_white = |x: usize| (SIZE / 4..SIZE / 2).contains(&x);
        let area = Area {
            x: 0.25,
            y: 0.25,
            width: 0.5,
            height: 0.5,
        };
        let (luma, _) = scale(SIZE, area, |x| {
            [if is_white(x) { 235 } else { 16 }, 128, 128]
        });
        assert!(luma[2..SIZE / 2 - 2].iter().all(|&y| y >= 234), "{luma:?}");
        assert!(luma[SIZE / 2 + 2..].iter().all(|&y| y <= 17), "{luma:?}");
    }

    #[test]
    fn is_black_outside_of_the_picture() {
        let area = Area {
            x: -0.5,
            y: 0.0,
            width: 2.0,
            height: 1.0,
        };
        let (luma, chroma) = scale(SIZE, area, |_| [200, 60, 180]);
        for x in [0, SIZE / 4 - 1, SIZE * 3 / 4, SIZE - 1] {
            assert_eq!((luma[x], chroma[x]), (16, 128), "{x}");
        }
        assert_eq!(luma[SIZE / 2], 200);
        assert_eq!(chroma[SIZE / 2..][..2], [60, 180]);
    }
}
