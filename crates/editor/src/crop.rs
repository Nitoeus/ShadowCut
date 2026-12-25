use std::ops::RangeInclusive;

use serde::{Deserialize, Serialize};
use shadowcut_media::Area;

/// The part of a picture that fills the whole frame.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Crop {
    /// The middle of the part, in fractions of the picture.
    pub x: f32,
    pub y: f32,
    /// How many times larger it becomes, at least 1.
    pub factor: f32,
}

impl Default for Crop {
    fn default() -> Self {
        Self {
            x: 0.5,
            y: 0.5,
            factor: 1.0,
        }
    }
}

impl Crop {
    pub fn area(&self) -> Area {
        let size = 1.0 / self.factor;
        let start = |middle: f32| (middle - size / 2.0).clamp(0.0, 1.0 - size);
        Area {
            x: start(self.x),
            y: start(self.y),
            width: size,
            height: size,
        }
    }

    /// Where the part is, from 0 at the left or top to 1 at the other end.
    pub fn place(&self) -> (f32, f32) {
        let area = self.area();
        let room = 1.0 - area.width;
        if room <= 0.0 {
            return (0.5, 0.5);
        }
        (area.x / room, area.y / room)
    }

    /// Chooses the part like [`Self::place`], and leaves out what stays.
    pub fn set_place(&mut self, across: Option<f32>, down: Option<f32>) {
        let size = 1.0 / self.factor;
        let middle = |place: f32| place.clamp(0.0, 1.0) * (1.0 - size) + size / 2.0;
        self.x = across.map_or(self.x, middle);
        self.y = down.map_or(self.y, middle);
    }

    /// Moves the picture below the frame, in fractions of the frame.
    pub fn pan(&mut self, x: f32, y: f32) {
        // Starts from what is visible, so every movement has an effect.
        let area = self.area();
        self.show_from(area.x - x * area.width, area.y - y * area.height);
    }

    /// Changes the size, while a place of the frame shows the same as before.
    pub fn enlarge(&mut self, factor: f32, (x, y): (f32, f32)) {
        let before = self.area();
        self.factor = factor;
        let size = 1.0 / factor;
        self.show_from(
            before.x + x * (before.width - size),
            before.y + y * (before.height - size),
        );
    }

    /// Lets the part start here, as far as there is room.
    fn show_from(&mut self, x: f32, y: f32) {
        let size = 1.0 / self.factor;
        let middle = |start: f32| start.clamp(0.0, 1.0 - size) + size / 2.0;
        (self.x, self.y) = (middle(x), middle(y));
    }

    pub(crate) fn is_valid(&self, factors: RangeInclusive<f32>) -> bool {
        factors.contains(&self.factor)
            && (0.0..=1.0).contains(&self.x)
            && (0.0..=1.0).contains(&self.y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_everything_at_first() {
        let mut crop = Crop::default();
        assert_eq!(crop.area(), Area::WHOLE);
        assert_eq!(crop.place(), (0.5, 0.5));
        // Without anything outside, there is nowhere to go.
        crop.pan(0.4, -0.4);
        crop.set_place(Some(1.0), None);
        assert_eq!(crop, Crop::default());
    }

    #[test]
    fn comes_closer_to_the_mouse() {
        let mut crop = Crop::default();
        let below = |crop: &Crop, x: f32| crop.area().x + x * crop.area().width;
        crop.enlarge(2.0, (0.8, 0.5));
        assert!((below(&crop, 0.8) - 0.8).abs() < 1e-5);
        crop.enlarge(4.0, (0.8, 0.5));
        assert!((below(&crop, 0.8) - 0.8).abs() < 1e-5);
        crop.enlarge(1.0, (0.1, 0.9));
        assert_eq!(crop.area(), Area::WHOLE);
    }

    #[test]
    fn stops_at_the_edges() {
        let mut crop = Crop {
            factor: 2.0,
            ..Crop::default()
        };
        crop.pan(9.0, -0.25);
        assert_eq!((crop.area().x, crop.area().y), (0.0, 0.375));
        assert!(crop.is_valid(1.0..=5.0) && !crop.is_valid(3.0..=5.0));
    }
}
