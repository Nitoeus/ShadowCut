use serde::{Deserialize, Serialize};

use crate::area::Area;
use crate::rotation::turned;

/// Changes the colors of a picture. Every value goes from -1 to 1, and 0 leaves
/// the picture as it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Colors {
    pub brightness: f32,
    pub contrast: f32,
    pub saturation: f32,
    /// Above 0 more red, below 0 more blue.
    pub warmth: f32,
}

impl Colors {
    /// Changes a small picture like `picture_reader.hlsl` changes a video.
    pub fn apply(self, pixels: &mut [[u8; 3]]) {
        let look = Look {
            colors: self,
            ..Look::default()
        };
        let [exponent, contrast, saturation, warmth] = look.color_factors();
        for pixel in pixels {
            let [red, green, blue] = pixel.map(|channel| f32::from(channel) / 255.0);
            let light = 0.2126 * red + 0.7152 * green + 0.0722 * blue;
            let (cb, cr) = ((blue - light) / 1.8556, (red - light) / 1.5748);
            let light = (light.powf(exponent) - 0.5) * contrast + 0.5;
            let light = light.clamp(0.0, 1.0);
            let cb = cb * contrast * saturation - warmth * light;
            let cr = cr * contrast * saturation + warmth * light;
            let changed = [
                light + 1.5748 * cr,
                light - 0.187_324 * cb - 0.468_124 * cr,
                light + 1.8556 * cb,
            ];
            *pixel = changed.map(|channel| (channel.clamp(0.0, 1.0) * 255.0).round() as u8);
        }
    }
}

/// How a picture is drawn: turned, with other colors, or darker.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// Quarter turns to the right.
    pub turns: u8,
    /// Left and right are exchanged after turning.
    pub is_mirrored: bool,
    pub colors: Colors,
    /// 0 is black, 1 leaves the picture as it is.
    pub light: f32,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            turns: 0,
            is_mirrored: false,
            colors: Colors::default(),
            light: 1.0,
        }
    }
}

impl Look {
    /// Like [`Area::fitting`], for the turned picture.
    pub fn fitting(&self, picture: (u32, u32), frame: (u32, u32)) -> Area {
        Area::fitting(self.turned(picture), frame)
    }

    /// The width and height after turning.
    pub(crate) fn turned(&self, size: (u32, u32)) -> (u32, u32) {
        turned(size, self.turns)
    }

    /// The same for a picture that lies on its side, and must be turned first.
    pub(crate) fn after_turns(self, turns: u8) -> Self {
        Self {
            turns: (self.turns % 4 + turns) % 4,
            ..self
        }
    }

    /// Finds a position of the new picture in the old one: both rows are
    /// multiplied with (x, y, 1).
    pub(crate) fn rows(&self) -> [[f32; 3]; 2] {
        let reversed = |[x, y, offset]: [f32; 3]| [-x, -y, 1.0 - offset];
        let (mut across, down) = ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        if self.is_mirrored {
            across = reversed(across);
        }
        match self.turns % 4 {
            0 => [across, down],
            1 => [down, reversed(across)],
            2 => [reversed(across), reversed(down)],
            _ => [reversed(down), across],
        }
    }

    /// What the shader calculates with: the exponent of the brightness, and the
    /// factors of contrast, saturation and warmth.
    pub(crate) fn color_factors(&self) -> [f32; 4] {
        /// How much the strongest warmth moves the color of white.
        const WARMEST: f32 = 0.1;
        let colors = self.colors;
        [
            (-colors.brightness).exp2(),
            colors.contrast.exp2(),
            1.0 + colors.saturation,
            colors.warmth * WARMEST,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(look: Look, x: f32, y: f32) -> (f32, f32) {
        let [across, down] = look.rows();
        let find = |row: [f32; 3]| row[0] * x + row[1] * y + row[2];
        (find(across), find(down))
    }

    #[test]
    fn turns_to_the_right_and_mirrors_afterwards() {
        let look = |turns, is_mirrored| Look {
            turns,
            is_mirrored,
            ..Look::default()
        };
        assert_eq!(source(look(0, false), 0.2, 0.3), (0.2, 0.3));
        assert_eq!(source(look(0, true), 0.0, 0.3), (1.0, 0.3));
        // The lower left corner comes to the upper left, and so on.
        assert_eq!(source(look(1, false), 0.0, 0.0), (0.0, 1.0));
        assert_eq!(source(look(2, false), 0.0, 0.0), (1.0, 1.0));
        assert_eq!(source(look(3, false), 0.0, 0.0), (1.0, 0.0));
        assert_eq!(source(look(1, true), 1.0, 0.0), (0.0, 1.0));
    }

    #[test]
    fn changes_the_colors_of_pixels() {
        let changed = |colors: Colors| {
            let mut pixels = [[255, 255, 255], [200, 80, 40], [0, 0, 0]];
            colors.apply(&mut pixels);
            pixels
        };
        let usual = [[255, 255, 255], [200, 80, 40], [0, 0, 0]];
        assert_eq!(changed(Colors::default()), usual);
        let gray = changed(Colors {
            saturation: -1.0,
            ..Colors::default()
        });
        assert!(gray.iter().all(|[r, g, b]| r == g && g == b));
        let warm = changed(Colors {
            warmth: 1.0,
            ..Colors::default()
        });
        assert!(warm[0][0] > warm[0][2] && warm[2] == [0, 0, 0]);
        let bright = changed(Colors {
            brightness: 0.5,
            ..Colors::default()
        });
        assert!(bright[1].iter().zip(usual[1]).all(|(new, old)| *new > old));
    }

    #[test]
    fn turns_pictures_upright_first() {
        for (file, chosen) in [(1, 0), (0, 3), (3, 2), (2, 255)] {
            let look = Look {
                turns: chosen,
                is_mirrored: true,
                ..Look::default()
            };
            // One after the other: the new look finds a position in the upright
            // picture, and that one is somewhere in the file.
            let upright = Look {
                turns: file,
                ..Look::default()
            };
            let (x, y) = source(look, 0.2, 0.3);
            let (wanted, found) = (
                source(upright, x, y),
                source(look.after_turns(file), 0.2, 0.3),
            );
            assert!((wanted.0 - found.0).abs() < 1e-6 && (wanted.1 - found.1).abs() < 1e-6);
        }
    }

    #[test]
    fn a_turned_picture_gets_bars_at_its_sides() {
        let look = Look {
            turns: 1,
            ..Look::default()
        };
        let area = look.fitting((1920, 1080), (1920, 1080));
        assert!(area.width > 3.0 && area.height == 1.0);
        let area = Look::default().fitting((1920, 1080), (1920, 1080));
        assert_eq!(area, Area::WHOLE);
    }
}
