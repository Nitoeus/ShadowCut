use serde::{Deserialize, Serialize};
use shadowcut_media::{Colors, Look};

use crate::crop::Crop;
use crate::spans::Span;
use crate::zoom::HIGHEST_ZOOM;

/// How a whole picture piece looks, from its first to its last moment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Style {
    pub crop: Crop,
    /// Quarter turns to the right.
    turns: u8,
    is_mirrored: bool,
    pub colors: Colors,
    /// How it comes out of the dark, and goes back.
    pub fade_in: Fade,
    pub fade_out: Fade,
}

/// How long it takes to become bright or dark, in microseconds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fade {
    length: i64,
    /// How much of it was cut off, so a divided fade continues in the other
    /// piece.
    cut: i64,
}

impl Fade {
    pub fn new(length: i64) -> Self {
        Self { length, cut: 0 }
    }

    /// How long it is visible.
    pub fn visible(self) -> i64 {
        self.length - self.cut
    }

    fn shorten(&mut self, by: i64) {
        self.cut += by;
        if self.cut >= self.length {
            *self = Self::default();
        }
    }

    /// How bright the picture is at a distance from the edge of its piece.
    fn light(self, distance: i64) -> f32 {
        if self.length == 0 {
            return 1.0;
        }
        ((distance + self.cut) as f32 / self.length as f32).clamp(0.0, 1.0)
    }

    fn is_valid(self) -> bool {
        self == Self::default() || (0..self.length).contains(&self.cut)
    }
}

impl Style {
    /// Quarter turns to the right, and whether it is mirrored.
    pub fn orientation(&self) -> (u8, bool) {
        (self.turns, self.is_mirrored)
    }

    /// Turns what is seen to the right.
    pub fn turn(&mut self) {
        // Mirrored pictures turn the other way.
        self.turns = (self.turns + if self.is_mirrored { 3 } else { 1 }) % 4;
    }

    /// Exchanges left and right, or above and below.
    pub fn mirror(&mut self, is_upright: bool) {
        self.is_mirrored = !self.is_mirrored;
        if is_upright {
            self.turns = (self.turns + 2) % 4;
        }
    }

    /// Shows the whole picture as it was recorded, in its own colors.
    pub fn reset_place(&mut self) {
        *self = Self {
            colors: self.colors,
            fade_in: self.fade_in,
            fade_out: self.fade_out,
            ..Self::default()
        };
    }

    /// Whether it changes nothing.
    pub fn is_plain(&self) -> bool {
        *self == Self::default()
    }

    /// Follows a piece that lost something of its start or its end. What
    /// remains looks as before.
    pub(crate) fn shorten(&mut self, start: i64, end: i64) {
        self.fade_in.shorten(start);
        self.fade_out.shorten(end);
    }

    /// How the piece that shows `source` looks at a time of the footage.
    pub(crate) fn look_at(&self, source: Span, time: i64) -> Look {
        let light = self.fade_in.light(time - source.start);
        Look {
            turns: self.turns,
            is_mirrored: self.is_mirrored,
            colors: self.colors,
            light: light.min(self.fade_out.light(source.end - time)),
        }
    }

    /// Until when it becomes bright, and from when it becomes dark.
    fn fade_edges(&self, source: Span) -> (i64, i64) {
        (
            source.start + self.fade_in.visible(),
            source.end - self.fade_out.visible(),
        )
    }

    pub(crate) fn is_fading(&self, source: Span, time: i64) -> bool {
        let (bright, darker) = self.fade_edges(source);
        time < bright || (time >= darker && time < source.end)
    }

    /// When it becomes brighter or darker next, if a new picture is needed every
    /// `step`.
    pub(crate) fn next_change(&self, source: Span, time: i64, step: i64) -> Option<i64> {
        if self.is_fading(source, time) {
            return Some(time + step);
        }
        let (_, darker) = self.fade_edges(source);
        (time < darker && darker < source.end).then_some(darker)
    }

    pub(crate) fn is_valid(&self) -> bool {
        let colors = self.colors;
        let values = [
            colors.brightness,
            colors.contrast,
            colors.saturation,
            colors.warmth,
        ];
        self.turns < 4
            && self.crop.is_valid(1.0..=HIGHEST_ZOOM)
            && values.iter().all(|value| (-1.0..=1.0).contains(value))
            && self.fade_in.is_valid()
            && self.fade_out.is_valid()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: i64 = 1_000_000;
    const SOURCE: Span = Span {
        start: 10 * SECOND,
        end: 20 * SECOND,
    };

    #[test]
    fn turns_what_is_seen() {
        let mut style = Style::default();
        style.mirror(false);
        style.turn();
        assert_eq!(style.orientation(), (3, true));
        style.turn();
        style.turn();
        style.turn();
        style.mirror(false);
        assert!(style.is_plain());
        // Both together are half a turn.
        style.mirror(true);
        style.mirror(false);
        assert_eq!(style.orientation(), (2, false));
        style.reset_place();
        assert!(style.is_plain());
    }

    #[test]
    fn becomes_bright_and_dark() {
        let style = Style {
            fade_in: Fade::new(2 * SECOND),
            fade_out: Fade::new(4 * SECOND),
            ..Style::default()
        };
        let light = |second| style.look_at(SOURCE, second * SECOND).light;
        assert_eq!([10, 11, 12, 16, 18].map(light), [0.0, 0.5, 1.0, 1.0, 0.5]);
    }

    #[test]
    fn needs_new_pictures_only_while_it_fades() {
        let style = Style {
            fade_in: Fade::new(SECOND),
            fade_out: Fade::new(2 * SECOND),
            ..Style::default()
        };
        let next = |time| style.next_change(SOURCE, time, 100);
        assert_eq!(next(SOURCE.start), Some(SOURCE.start + 100));
        assert_eq!(next(11 * SECOND), Some(18 * SECOND));
        assert_eq!(next(18 * SECOND), Some(18 * SECOND + 100));
        assert!(!style.is_fading(SOURCE, 15 * SECOND));
        assert_eq!(
            Style::default().next_change(SOURCE, SOURCE.start, 100),
            None
        );
    }

    #[test]
    fn refuses_what_makes_no_sense() {
        assert!(Style::default().is_valid());
        let mut style = Style::default();
        style.colors.warmth = 1.5;
        assert!(!style.is_valid());
        style = Style::default();
        style.crop.factor = 0.5;
        assert!(!style.is_valid());
        style = Style::default();
        style.fade_in = Fade { length: 5, cut: 5 };
        assert!(!style.is_valid());
    }
}
