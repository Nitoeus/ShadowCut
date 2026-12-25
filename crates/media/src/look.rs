use serde::{Deserialize, Serialize};

use crate::area::Area;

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
    pub(crate) fn turned(&self, (width, height): (u32, u32)) -> (u32, u32) {
        if self.turns % 2 == 1 {
            (height, width)
        } else {
            (width, height)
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
