use shadowcut_platform::During;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_RENDER_TARGET, D3D11_CPU_ACCESS_READ, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE,
    D3D11_USAGE_STAGING, ID3D11Device, ID3D11DeviceContext, ID3D11PixelShader,
    ID3D11RenderTargetView, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM;
use windows::core::s;

use crate::area::Area;
use crate::drawing::{Exclusive, pixel_shader};
use crate::error::Result;
use crate::look::Look;
use crate::picture_source::{PictureSource, SHADERS, texture};
use crate::video_decoder::DecodedFrame;

/// A picture in normal memory, as rows of RGB pixels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<[u8; 3]>,
}

/// Scales decoded pictures on the GPU and brings them to normal memory.
pub struct PictureReader {
    context: ID3D11DeviceContext,
    source: PictureSource,
    size: (u32, u32),
    shader: ID3D11PixelShader,
    target: ID3D11Texture2D,
    target_view: ID3D11RenderTargetView,
    readable: ID3D11Texture2D,
}

impl PictureReader {
    /// Prepares pictures of `size`.
    pub fn new(
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
        size: (u32, u32),
    ) -> Result<Self> {
        let target = texture(device, size, DXGI_FORMAT_R8G8B8A8_UNORM, |desc| {
            desc.BindFlags = D3D11_BIND_RENDER_TARGET.0 as u32;
        })?;
        let readable = texture(device, size, DXGI_FORMAT_R8G8B8A8_UNORM, |desc| {
            desc.Usage = D3D11_USAGE_STAGING;
            desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        })?;
        let mut target_view = None;
        unsafe { device.CreateRenderTargetView(&target, None, Some(&mut target_view)) }
            .during("prepare the preview")?;
        Ok(Self {
            source: PictureSource::new(device, context)?,
            context: context.clone(),
            size,
            shader: pixel_shader(device, SHADERS, s!("rgb"))?,
            target,
            target_view: target_view.expect("a successful call returns a view"),
            readable,
        })
    }

    /// Width and height of the new pictures.
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// Reads a part of a picture.
    pub fn read(&mut self, frame: &DecodedFrame, area: Area, look: Look) -> Result<Picture> {
        let _exclusive = Exclusive::new(&self.context)?;
        self.source.load(frame)?;
        self.draw(area, look.after_turns(frame.turns()))?;
        self.download()
    }

    fn draw(&mut self, area: Area, look: Look) -> Result<()> {
        let target = (&self.shader, &self.target_view, self.size);
        self.source.draw((area, look), self.size, &[target])
    }

    fn download(&self) -> Result<Picture> {
        let (width, height) = self.size;
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        unsafe {
            self.context.CopyResource(&self.readable, &self.target);
            self.context
                .Map(&self.readable, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
        }
        .during("read a picture from the graphics card")?;
        let mut pixels = Vec::with_capacity(width as usize * height as usize);
        for row in 0..height as usize {
            // SAFETY: a mapped texture holds `height` rows of `RowPitch` bytes.
            let row = unsafe {
                let start = mapped
                    .pData
                    .cast::<u8>()
                    .add(row * mapped.RowPitch as usize);
                std::slice::from_raw_parts(start.cast::<[u8; 4]>(), width as usize)
            };
            pixels.extend(row.iter().map(|&[red, green, blue, _]| [red, green, blue]));
        }
        unsafe { self.context.Unmap(&self.readable, 0) };
        Ok(Picture {
            width,
            height,
            pixels,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drawing::testing::software_device;
    use crate::look::Colors;
    use crate::picture_source::testing::{SIZE, fill};

    /// Fills a video picture with one color per column and scales it.
    fn read(size: u32, yuv: impl Fn(usize) -> [u8; 3]) -> Picture {
        read_as(Look::default(), size, yuv)
    }

    fn read_as(look: Look, size: u32, yuv: impl Fn(usize) -> [u8; 3]) -> Picture {
        let (device, context) = software_device();
        let mut reader = PictureReader::new(&device, &context, (size, size)).unwrap();
        fill(&mut reader.source, yuv);
        reader.draw(Area::WHOLE, look).unwrap();
        reader.download().unwrap()
    }

    fn close(actual: [u8; 3], expected: [u8; 3]) -> bool {
        actual.iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 2)
    }

    #[test]
    fn restores_the_bt709_reference_colors() {
        // The published 8-bit BT.709 values and the RGB colors they stand for.
        let references = [
            ([16, 128, 128], [0, 0, 0]),
            ([235, 128, 128], [255, 255, 255]),
            ([63, 102, 240], [255, 0, 0]),
            ([173, 42, 26], [0, 255, 0]),
            ([32, 240, 118], [0, 0, 255]),
        ];
        for (yuv, expected) in references {
            let picture = read(16, |_| yuv);
            assert_eq!(picture.pixels.len(), 16 * 16);
            assert!(
                picture.pixels.iter().all(|&pixel| close(pixel, expected)),
                "{yuv:?} became {:?}",
                picture.pixels[0]
            );
        }
    }

    #[test]
    fn blends_fine_details_when_shrinking() {
        // Black and white columns become an even gray instead of a pattern.
        let picture = read(8, |x| [if x % 2 == 0 { 16 } else { 235 }, 128, 128]);
        for pixel in &picture.pixels {
            assert!((120..=136).contains(&pixel[0]), "{pixel:?}");
        }
    }

    #[test]
    fn changes_colors() {
        let red = |_: usize| [63, 102, 240];
        let with = |colors| {
            let look = Look {
                colors,
                ..Look::default()
            };
            read_as(look, 16, red).pixels[0]
        };
        let gray = with(Colors {
            saturation: -1.0,
            ..Colors::default()
        });
        assert!(gray[0].abs_diff(gray[1]) <= 1 && gray[1].abs_diff(gray[2]) <= 1);
        let brighter = with(Colors {
            brightness: 0.5,
            saturation: -1.0,
            ..Colors::default()
        });
        assert!(brighter[0] > gray[0] + 20, "{gray:?} {brighter:?}");
        let cold = with(Colors {
            saturation: -1.0,
            warmth: -1.0,
            ..Colors::default()
        });
        assert!(cold[2] > cold[0], "{cold:?}");
    }

    #[test]
    fn becomes_dark() {
        let half = Look {
            light: 0.5,
            ..Look::default()
        };
        let pixel = read_as(half, 16, |_| [235, 128, 128]).pixels[0];
        assert!(close(pixel, [128; 3]), "{pixel:?}");
        let black = Look { light: 0.0, ..half };
        let pixel = read_as(black, 16, |_| [63, 102, 240]).pixels[0];
        assert!(close(pixel, [0; 3]), "{pixel:?}");
    }

    #[test]
    fn turns_and_mirrors() {
        let halves = |x: usize| [if x < SIZE / 2 { 16 } else { 235 }, 128, 128];
        let read = |turns, is_mirrored| {
            let look = Look {
                turns,
                is_mirrored,
                ..Look::default()
            };
            let picture = read_as(look, 16, halves);
            let corner = |x: usize, y: usize| picture.pixels[y * 16 + x][0] > 128;
            [corner(0, 0), corner(15, 0), corner(0, 15)]
        };
        assert_eq!(read(0, false), [false, true, false]);
        assert_eq!(read(0, true), [true, false, true]);
        // What was on the left is above, and then below.
        assert_eq!(read(1, false), [false, false, true]);
        assert_eq!(read(3, false), [true, true, false]);
    }

    #[test]
    fn keeps_the_sides_apart() {
        let picture = read(16, |x| [if x < SIZE / 2 { 16 } else { 235 }, 128, 128]);
        for row in picture.pixels.chunks(16) {
            assert!(close(row[0], [0; 3]) && close(row[15], [255; 3]));
        }
    }
}
