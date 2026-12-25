//! A bitmap in memory that both GDI and this program can draw on.

use std::ffi::c_void;

use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
    DeleteDC, DeleteObject, GdiFlush, HBITMAP, HDC, HGDIOBJ, SelectObject,
};
use windows::core::Result;

pub struct Canvas {
    pub dc: HDC,
    pub width: usize,
    pub height: usize,
    bitmap: HBITMAP,
    first: HGDIOBJ,
    pixels: *mut u32,
}

impl Canvas {
    /// Every pixel starts as zero, which is transparent black.
    pub fn new(width: usize, height: usize) -> Result<Self> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                // The first row is at the top.
                biHeight: -(height as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pixels: *mut c_void = std::ptr::null_mut();
        let bitmap =
            unsafe { CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut pixels, None, 0) }?;
        // Both objects are released together, when the canvas is dropped.
        let dc = unsafe { CreateCompatibleDC(None) };
        Ok(Self {
            dc,
            width,
            height,
            bitmap,
            first: unsafe { SelectObject(dc, bitmap.into()) },
            pixels: pixels.cast(),
        })
    }

    pub fn pixels(&mut self) -> &mut [u32] {
        // GDI may still have work waiting.
        let _ = unsafe { GdiFlush() };
        // SAFETY: the bitmap has this many pixels and lives as long as `self`.
        unsafe { std::slice::from_raw_parts_mut(self.pixels, self.width * self.height) }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.first);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}
