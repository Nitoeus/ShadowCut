//! The small pictures that fill the pieces of the timeline.

use std::collections::BTreeMap;

use shadowcut_editor::Span;
use slint::{Image, Rgb8Pixel, SharedPixelBuffer};

use crate::ui::Thumbnail;

/// The space between two pieces, in the units of the window.
const GAP: f32 = 4.0;
/// Distances between the pictures are this, or doubled several times. So most
/// of them stay useful while zooming.
const SHORTEST_STEP: i64 = 12_500;
/// More pictures would only cost memory.
const MOST: usize = 240;

/// Small pictures by their times in the footage.
#[derive(Default)]
pub struct Tiles {
    pictures: BTreeMap<i64, Tile>,
}

struct Tile {
    image: Image,
    /// How high it should be, in pixels. The image can differ by rounding.
    wanted_height: u32,
}

/// How the timeline is shown at the moment.
#[derive(Clone, Copy)]
pub struct Scale {
    /// The part of the timeline that is visible.
    pub view: Span,
    /// The width of the timeline and the size of a small picture, in the units
    /// of the window.
    pub width: f32,
    pub tile_width: f32,
    pub tile_height: f32,
    /// How many pixels a unit of the window has.
    pub pixels: f32,
}

/// A picture of the timeline as it is shown.
#[derive(Clone, Copy)]
pub struct ShownPicture {
    /// Where it is on the timeline.
    pub span: Span,
    /// Where it starts in the footage.
    pub source: i64,
    /// Where its clip starts in the footage.
    pub clip: i64,
    /// Floats above the others while the mouse moves it.
    pub is_lifted: bool,
}

impl Scale {
    fn position(&self, time: i64) -> f32 {
        let part = (time - self.view.start) as f64 / self.view.length().max(1) as f64;
        (part * f64::from(self.width)) as f32
    }

    /// The height of a small picture in pixels.
    pub fn wanted_height(&self) -> u32 {
        (self.tile_height * self.pixels).round() as u32
    }

    /// The time between two small pictures. It is never longer than what one of
    /// them covers.
    fn step(&self) -> i64 {
        let covered = self.view.length() as f64 * f64::from(self.tile_width / self.width.max(1.0));
        let mut step = SHORTEST_STEP;
        while step as f64 * 2.0 <= covered {
            step *= 2;
        }
        step
    }
}

impl ShownPicture {
    /// Every small picture with its time in the footage, and the times of the
    /// timeline that it covers.
    fn tiles(self, scale: &Scale) -> impl Iterator<Item = (i64, Span)> + use<> {
        let step = scale.step();
        let offset = self.span.start - self.source;
        let shown = self.span.within(scale.view);
        let (first, last) = if shown.is_empty() {
            (0, 0)
        } else {
            let (start, end) = (shown.start - offset, shown.end - offset);
            (start.div_euclid(step), (end - 1).div_euclid(step) + 1)
        };
        (first..last).map(move |number| {
            let tile = Span {
                start: (number * step).max(self.clip),
                end: (number + 1) * step,
            };
            let covered = Span {
                start: tile.start + offset,
                end: tile.end + offset,
            };
            (tile.start, covered)
        })
    }
}

impl Tiles {
    /// The times of small pictures that are needed and not known yet in the right
    /// size.
    pub fn missing(&mut self, pictures: &[ShownPicture], scale: &Scale) -> Vec<i64> {
        if scale.width <= 0.0 {
            return Vec::new();
        }
        let mut needed: Vec<i64> = pictures
            .iter()
            .flat_map(|picture| picture.tiles(scale))
            .map(|(time, _)| time)
            .collect();
        needed.sort_unstable();
        needed.dedup();
        if self.pictures.len() > MOST {
            self.pictures
                .retain(|time, _| needed.binary_search(time).is_ok());
        }
        let height = scale.wanted_height();
        let is_known = |time: i64| {
            let tile = self.pictures.get(&time);
            tile.is_some_and(|tile| tile.wanted_height == height)
        };
        needed.retain(|&time| !is_known(time));
        needed
    }

    pub fn add(&mut self, time: i64, wanted_height: u32, picture: SharedPixelBuffer<Rgb8Pixel>) {
        let image = Image::from_rgb8(picture);
        let tile = Tile {
            image,
            wanted_height,
        };
        self.pictures.insert(time, tile);
    }

    /// Cuts the small pictures so that they fill a piece side by side.
    pub fn arrange(&self, picture: ShownPicture, scale: &Scale) -> Vec<Thumbnail> {
        if scale.width <= 0.0 {
            return Vec::new();
        }
        let left = scale.position(picture.span.start) + GAP / 2.0;
        let right = scale.position(picture.span.end) - GAP / 2.0;
        let arranged = picture.tiles(scale).filter_map(|(time, covered)| {
            let image = &self.nearest(time)?.1.image;
            let size = image.size();
            // Until the right size is known, another one is stretched.
            let pixels = size.height as f32 / scale.tile_height;
            let tile = scale.position(covered.start);
            let start = tile.max(left);
            let end = scale.position(covered.end).min(right);
            let end = end.min(tile + size.width as f32 / pixels);
            (end > start).then(|| Thumbnail {
                x: start,
                width: end - start,
                clip_x: ((start - tile) * pixels) as i32,
                clip_width: (((end - start) * pixels).round() as i32).max(1),
                picture: image.clone(),
                lifted: picture.is_lifted,
            })
        });
        arranged.collect()
    }

    /// The picture for a time of the footage, with its own time and height.
    pub fn closest(&self, time: i64) -> Option<((i64, u32), &Image)> {
        let (time, tile) = self.nearest(time)?;
        Some(((time, tile.wanted_height), &tile.image))
    }

    /// The tile for a time. An older one fills the place until it is known.
    fn nearest(&self, time: i64) -> Option<(i64, &Tile)> {
        let before = self.pictures.range(..=time).next_back();
        let after = self.pictures.range(time..).next();
        before.or(after).map(|(&time, tile)| (time, tile))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: i64 = 1_000_000;

    fn scale(end: i64) -> Scale {
        Scale {
            view: Span { start: 0, end },
            width: 1000.0,
            tile_width: 100.0,
            tile_height: 52.0,
            pixels: 1.0,
        }
    }

    fn picture(start: i64, end: i64, source: i64, clip: i64) -> ShownPicture {
        ShownPicture {
            span: Span { start, end },
            source,
            clip,
            is_lifted: false,
        }
    }

    #[test]
    fn needs_no_new_pictures_when_a_piece_moves() {
        let mut tiles = Tiles::default();
        let scale = scale(20 * SECOND);
        let first = picture(0, 10 * SECOND, 5 * SECOND, 0);
        let missing = tiles.missing(&[first], &scale);
        assert!(!missing.is_empty() && missing.len() <= 20);
        for time in missing {
            tiles.add(time, 52, SharedPixelBuffer::new(100, 52));
        }
        let moved = picture(7 * SECOND, 17 * SECOND, 5 * SECOND, 0);
        assert!(tiles.missing(&[moved], &scale).is_empty());
    }

    #[test]
    fn higher_rows_stretch_what_is_known_until_it_is_read_again() {
        let mut tiles = Tiles::default();
        let small = scale(20 * SECOND);
        let piece = picture(0, 10 * SECOND, 0, 0);
        for time in tiles.missing(&[piece], &small) {
            tiles.add(time, 52, SharedPixelBuffer::new(100, 52));
        }
        let large = Scale {
            tile_width: 200.0,
            tile_height: 104.0,
            ..small
        };
        assert!(!tiles.missing(&[piece], &large).is_empty());
        let arranged = tiles.arrange(piece, &large);
        for pair in arranged.windows(2) {
            assert!((pair[0].x + pair[0].width - pair[1].x).abs() < 0.01);
        }
        assert!(arranged.iter().all(|t| t.clip_x + t.clip_width <= 101));
    }

    #[test]
    fn never_shows_another_clip() {
        let mut tiles = Tiles::default();
        let start = 10 * SECOND + 1;
        let second = picture(0, 5 * SECOND, start, start);
        let missing = tiles.missing(&[second], &scale(20 * SECOND));
        assert_eq!(missing[0], start);
    }

    #[test]
    fn fills_a_piece_without_gaps() {
        let mut tiles = Tiles::default();
        let scale = scale(20 * SECOND);
        let piece = picture(3 * SECOND, 9 * SECOND, 1_234_567, 0);
        for time in tiles.missing(&[piece], &scale) {
            tiles.add(time, 52, SharedPixelBuffer::new(100, 52));
        }
        let arranged = tiles.arrange(piece, &scale);
        assert!((arranged[0].x - 152.0).abs() < 0.01);
        for pair in arranged.windows(2) {
            assert!((pair[0].x + pair[0].width - pair[1].x).abs() < 0.01);
        }
        let last = &arranged[arranged.len() - 1];
        assert!((last.x + last.width - 448.0).abs() < 0.01);
        assert!(arranged.iter().all(|t| t.clip_x + t.clip_width <= 101));
    }
}
