use std::path::Path;
use std::time::Duration;

use slint::{Rgb8Pixel, Rgba8Pixel, SharedPixelBuffer};
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits, HBITMAP,
    ReleaseDC,
};
use windows::Win32::Storage::EnhancedStorage::PKEY_Media_Duration;
use windows::Win32::UI::Shell::{
    IShellItem2, IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF, SIIGBF_ICONONLY,
    SIIGBF_THUMBNAILONLY,
};
use windows::core::{HSTRING, Interface};

const BYTES_PER_PIXEL: usize = 4;

/// Width, height, and four bytes per pixel: blue, green, red and opacity.
type Pixels = (u32, u32, Vec<u8>);

/// The length of a video. Needs COM.
pub fn duration(path: &Path) -> Option<Duration> {
    let ticks = unsafe { item(path)?.GetUInt64(&PKEY_Media_Duration) }.ok()?;
    Some(Duration::from_nanos(ticks * 100))
}

/// Shows a video or picture in at most `size` pixels. Uses the previews that
/// Windows keeps for Explorer, so nothing has to be decoded here. Needs COM.
pub fn picture(path: &Path, size: i32) -> Option<SharedPixelBuffer<Rgb8Pixel>> {
    image(path, size, SIIGBF_THUMBNAILONLY)
}

/// The icon of a program, on black. Needs COM.
pub fn icon(path: &Path, size: i32) -> Option<SharedPixelBuffer<Rgb8Pixel>> {
    image(path, size, SIIGBF_ICONONLY)
}

/// The icon of a program or shortcut. Its colors are multiplied with the
/// opacity. Needs COM.
pub fn clear_icon(path: &Path, size: i32) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
    let (width, height, data) = read_image(path, size, SIIGBF_ICONONLY)?;
    let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(width, height);
    multiply(&data, buffer.make_mut_slice());
    Some(buffer)
}

/// Windows multiplies the colors of some icons with their opacity, but not of
/// all. Drawing fails for a color that is brighter than its opacity allows.
fn multiply(data: &[u8], pixels: &mut [Rgba8Pixel]) {
    let (source, _) = data.as_chunks::<BYTES_PER_PIXEL>();
    // Very old icons have no opacity at all.
    let is_opaque = source.iter().all(|bgra| bgra[3] == 0);
    let is_multiplied = source
        .iter()
        .all(|&[blue, green, red, opacity]| blue.max(green).max(red) <= opacity);
    for (pixel, &[blue, green, red, opacity]) in pixels.iter_mut().zip(source) {
        let color = |color: u8| {
            if is_opaque || is_multiplied {
                color
            } else {
                (u16::from(color) * u16::from(opacity) / 255) as u8
            }
        };
        let shown = if is_opaque { u8::MAX } else { opacity };
        *pixel = Rgba8Pixel::new(color(red), color(green), color(blue), shown);
    }
}

fn image(path: &Path, size: i32, kind: SIIGBF) -> Option<SharedPixelBuffer<Rgb8Pixel>> {
    let (width, height, data) = read_image(path, size, kind)?;
    let mut buffer = SharedPixelBuffer::<Rgb8Pixel>::new(width, height);
    let (source, _) = data.as_chunks::<BYTES_PER_PIXEL>();
    for (pixel, bgrx) in buffer.make_mut_slice().iter_mut().zip(source) {
        *pixel = Rgb8Pixel::new(bgrx[2], bgrx[1], bgrx[0]);
    }
    Some(buffer)
}

fn read_image(path: &Path, size: i32, kind: SIIGBF) -> Option<Pixels> {
    let factory: IShellItemImageFactory = item(path)?.cast().ok()?;
    let size = SIZE { cx: size, cy: size };
    let bitmap = unsafe { factory.GetImage(size, kind) }.ok()?;
    let pixels = read_pixels(bitmap);
    // Fails only for an invalid bitmap, which was handled above.
    let _ = unsafe { DeleteObject(bitmap.into()) };
    pixels
}

fn item(path: &Path) -> Option<IShellItem2> {
    unsafe { SHCreateItemFromParsingName(&HSTRING::from(path), None) }.ok()
}

fn read_pixels(bitmap: HBITMAP) -> Option<Pixels> {
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            ..Default::default()
        },
        ..Default::default()
    };
    let screen = unsafe { GetDC(None) };
    let pixels = (|| {
        // Without a buffer, Windows only fills in the dimensions.
        let found = unsafe { GetDIBits(screen, bitmap, 0, 0, None, &mut info, DIB_RGB_COLORS) };
        let width = u32::try_from(info.bmiHeader.biWidth).ok()?;
        let height = info.bmiHeader.biHeight.unsigned_abs();
        if found == 0 || width == 0 || height == 0 {
            return None;
        }
        info.bmiHeader.biBitCount = 32;
        info.bmiHeader.biCompression = BI_RGB.0;
        // A negative height puts the first line at the top.
        info.bmiHeader.biHeight = -i32::try_from(height).ok()?;
        let mut data = vec![0u8; width as usize * height as usize * BYTES_PER_PIXEL];
        let lines = unsafe {
            GetDIBits(
                screen,
                bitmap,
                0,
                height,
                Some(data.as_mut_ptr().cast()),
                &mut info,
                DIB_RGB_COLORS,
            )
        };
        if lines == 0 {
            return None;
        }
        Some((width, height, data))
    })();
    unsafe { ReleaseDC(None, screen) };
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;

    fn multiplied(data: &[u8]) -> Vec<Rgba8Pixel> {
        let mut pixels = vec![Rgba8Pixel::default(); data.len() / BYTES_PER_PIXEL];
        multiply(data, &mut pixels);
        pixels
    }

    #[test]
    fn multiplies_colors_only_where_windows_did_not() {
        let straight = multiplied(&[0, 100, 255, 128, 9, 9, 9, 0]);
        assert_eq!(straight[0], Rgba8Pixel::new(128, 50, 0, 128));
        assert_eq!(straight[1], Rgba8Pixel::new(0, 0, 0, 0));
        let ready = multiplied(&[0, 50, 128, 128]);
        assert_eq!(ready[0], Rgba8Pixel::new(128, 50, 0, 128));
        let old = multiplied(&[1, 2, 3, 0]);
        assert_eq!(old[0], Rgba8Pixel::new(3, 2, 1, 255));
    }
}
