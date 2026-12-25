//! Draws text much larger with GDI and scales it down. That gives smooth
//! letters without loading another graphics library.

use windows::Win32::Foundation::{COLORREF, RECT};
use windows::Win32::Graphics::Gdi::{
    ANTIALIASED_QUALITY, CreateFontIndirectW, DT_END_ELLIPSIS, DT_NOPREFIX, DT_SINGLELINE,
    DT_VCENTER, DeleteObject, DrawTextW, GetTextFaceW, HDC, HFONT, LOGFONTW, SelectObject,
    SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::core::Result;

use super::canvas::Canvas;

const ENLARGED: usize = 4;

/// A font and what replaces it before Windows 11.
pub struct Typeface {
    names: [&'static str; 2],
    weight: i32,
}

pub const TITLE: Typeface = Typeface {
    names: ["Segoe UI Variable Display Semib", "Segoe UI Semibold"],
    weight: 600,
};
pub const DETAIL: Typeface = Typeface {
    names: ["Segoe UI Variable Text", "Segoe UI"],
    weight: 400,
};

/// How much of each pixel a line of text covers.
pub struct TextMask {
    pub width: usize,
    pub height: usize,
    covered: Vec<u8>,
}

impl TextMask {
    /// A text that is too long ends with three dots.
    pub fn draw(
        text: &str,
        typeface: &Typeface,
        size: f32,
        (width, height): (usize, usize),
    ) -> Result<Self> {
        let mut canvas = Canvas::new(width * ENLARGED, height * ENLARGED)?;
        let mut area = RECT {
            left: 0,
            top: 0,
            right: canvas.width as i32,
            bottom: canvas.height as i32,
        };
        let mut text: Vec<u16> = text.encode_utf16().collect();
        let format = DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX;
        unsafe {
            let font = typeface.open(canvas.dc, (size * ENLARGED as f32).round() as i32);
            let before = SelectObject(canvas.dc, font.into());
            SetBkMode(canvas.dc, TRANSPARENT);
            SetTextColor(canvas.dc, COLORREF(0xff_ffff));
            DrawTextW(canvas.dc, &mut text, &mut area, format);
            SelectObject(canvas.dc, before);
            let _ = DeleteObject(font.into());
        }
        Ok(Self {
            width,
            height,
            covered: scale_down(canvas.pixels(), width, height),
        })
    }

    /// From 0 to 1, and 0 outside.
    pub fn at(&self, x: usize, y: usize) -> f32 {
        if x >= self.width || y >= self.height {
            return 0.0;
        }
        f32::from(self.covered[y * self.width + x]) / 255.0
    }
}

impl Typeface {
    /// Windows silently picks any other font for a name it does not know.
    fn open(&self, dc: HDC, size: i32) -> HFONT {
        let [wanted, fallback] = self.names;
        let font = self.create(wanted, size);
        if font_name(dc, font) == wanted {
            return font;
        }
        let _ = unsafe { DeleteObject(font.into()) };
        self.create(fallback, size)
    }

    fn create(&self, name: &str, size: i32) -> HFONT {
        let mut font = LOGFONTW {
            lfHeight: -size,
            lfWeight: self.weight,
            lfQuality: ANTIALIASED_QUALITY,
            ..Default::default()
        };
        for (target, unit) in font.lfFaceName.iter_mut().zip(name.encode_utf16()) {
            *target = unit;
        }
        unsafe { CreateFontIndirectW(&font) }
    }
}

fn font_name(dc: HDC, font: HFONT) -> String {
    let mut name = [0; 64];
    let length = unsafe {
        let before = SelectObject(dc, font.into());
        let length = GetTextFaceW(dc, Some(&mut name));
        SelectObject(dc, before);
        length
    };
    let name = &name[..length.max(0) as usize];
    String::from_utf16_lossy(name)
        .trim_end_matches('\0')
        .to_owned()
}

/// The text is white on black, so each color says how much is covered.
fn scale_down(large: &[u32], width: usize, height: usize) -> Vec<u8> {
    let row = width * ENLARGED;
    let average = |x: usize, y: usize| {
        let sum: u32 = (0..ENLARGED * ENLARGED)
            .map(|part| {
                (
                    x * ENLARGED + part % ENLARGED,
                    y * ENLARGED + part / ENLARGED,
                )
            })
            .map(|(x, y)| large[y * row + x] >> 8 & 0xff)
            .sum();
        (sum / (ENLARGED * ENLARGED) as u32) as u8
    };
    (0..width * height)
        .map(|index| average(index % width, index / width))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_texts_stay_inside() {
        let size = (100, 22);
        let short = TextMask::draw("Klip", &TITLE, 16.0, size).unwrap();
        let long = TextMask::draw(&"Klip ".repeat(20), &DETAIL, 16.0, size).unwrap();
        assert!((0..22).all(|y| short.at(90, y) == 0.0));
        assert!((0..22).any(|y| (0..40).any(|x| short.at(x, y) > 0.9)));
        assert!((0..22).any(|y| (80..100).any(|x| long.at(x, y) > 0.5)));
        assert_eq!(short.at(100, 0), 0.0);
    }

    #[test]
    fn averages_the_large_picture() {
        let mut large = vec![0; 2 * ENLARGED * ENLARGED];
        for row in large.chunks_mut(2 * ENLARGED) {
            row[..ENLARGED / 2].fill(0xff_ffff);
        }
        assert_eq!(scale_down(&large, 2, 1), [127, 0]);
    }
}
