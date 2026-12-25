/// A part of a picture, in fractions of its width and height. It may be larger
/// than the picture: what lies outside is black.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Area {
    pub const WHOLE: Self = Self {
        x: 0.0,
        y: 0.0,
        width: 1.0,
        height: 1.0,
    };

    /// Shows a whole picture inside of a frame that may have another shape.
    pub fn fitting(picture: (u32, u32), frame: (u32, u32)) -> Self {
        let shape =
            |(width, height): (u32, u32)| f64::from(width.max(1)) / f64::from(height.max(1));
        let ratio = (shape(frame) / shape(picture)) as f32;
        // Rounded sizes of the same shape need no black line.
        if (ratio - 1.0).abs() < 0.005 {
            return Self::WHOLE;
        }
        let (width, height) = (ratio.max(1.0), (1.0 / ratio).max(1.0));
        Self {
            x: (1.0 - width) / 2.0,
            y: (1.0 - height) / 2.0,
            width,
            height,
        }
    }

    /// The part `inner` of this part.
    pub fn part(self, inner: Self) -> Self {
        Self {
            x: self.x + inner.x * self.width,
            y: self.y + inner.y * self.height,
            width: self.width * inner.width,
            height: self.height * inner.height,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_bars_only_for_other_shapes() {
        assert_eq!(Area::fitting((1920, 1080), (2560, 1440)), Area::WHOLE);
        assert_eq!(Area::fitting((2560, 1440), (853, 480)), Area::WHOLE);
        let wide = Area::fitting((1000, 1000), (2000, 1000));
        assert_eq!((wide.x, wide.width, wide.height), (-0.5, 2.0, 1.0));
        let tall = Area::fitting((2000, 1000), (1000, 1000));
        assert_eq!((tall.y, tall.height, tall.width), (-0.5, 2.0, 1.0));
    }

    #[test]
    fn finds_a_part_of_a_part() {
        let half = Area {
            x: 0.5,
            y: 0.0,
            width: 0.5,
            height: 0.5,
        };
        assert_eq!(Area::WHOLE.part(half), half);
        let quarter = half.part(half);
        assert_eq!((quarter.x, quarter.y), (0.75, 0.0));
        assert_eq!((quarter.width, quarter.height), (0.25, 0.25));
    }
}
