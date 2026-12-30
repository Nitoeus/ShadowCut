//! Draws a message, at any moment of its animation.

use shadowcut_protocol::NoticeKind;
use windows::core::Result;

use super::canvas::Canvas;
use super::motion::Pose;
use super::shapes::{Mark, coverage, distance_to_card};
use super::text::{DETAIL, TITLE, TextMask};

/// Sizes in pixels of a screen without scaling.
const WIDTH: f32 = 320.0;
const HEIGHT: f32 = 68.0;
const RADIUS: f32 = 16.0;
/// The distance to the corner of the screen.
pub const MARGIN: f32 = 20.0;
const DISC_CENTER: (f32, f32) = (34.0, 34.0);
const DISC_RADIUS: f32 = 20.0;
const MARK_SIZE: f32 = 22.0;
const TEXT_LEFT: f32 = 68.0;
const TEXT_RIGHT: f32 = 18.0;
const TITLE_TOP: f32 = 12.0;
const TITLE_HEIGHT: f32 = 24.0;
const TITLE_SIZE: f32 = 16.0;
const DETAIL_TOP: f32 = 35.0;
const DETAIL_HEIGHT: f32 = 20.0;
const DETAIL_SIZE: f32 = 13.0;
/// How far the text moves while it appears.
const TEXT_WAY: f32 = 14.0;

/// Colors as `0xRRGGBB`, the same as in the dark window.
const BACKGROUND: u32 = 0x1d_2228;
const TITLE_COLOR: u32 = 0xf3_f5f7;
const DETAIL_COLOR: u32 = 0xae_b6c0;
const SAVED: u32 = 0x62_d48b;
const MARKED: u32 = 0xff_c83d;
const STARTED: u32 = 0xff_5a64;
/// How much of its color the disc behind the mark has.
const DISC_TINT: f32 = 0.2;

/// A message, ready to be drawn. Reaches to the edge of the screen, so nothing
/// appears on a monitor beside it.
pub struct Picture {
    pub canvas: Canvas,
    scale: f32,
    mark: &'static Mark,
    tint: Color,
    title: TextMask,
    detail: TextMask,
}

type Color = [f32; 3];

impl Picture {
    pub fn new(kind: NoticeKind, title: &str, detail: &str, scale: f32) -> Result<Self> {
        let px = |size: f32| (size * scale).round() as usize;
        let width = WIDTH - TEXT_LEFT - TEXT_RIGHT;
        let line = |text: &str, typeface, size: f32, height: f32| {
            TextMask::draw(text, typeface, size * scale, (px(width), px(height)))
        };
        Ok(Self {
            canvas: Canvas::new(px(WIDTH + MARGIN), px(HEIGHT))?,
            scale,
            mark: Mark::of(kind),
            tint: color(tint(kind)),
            title: line(title, &TITLE, TITLE_SIZE, TITLE_HEIGHT)?,
            detail: line(detail, &DETAIL, DETAIL_SIZE, DETAIL_HEIGHT)?,
        })
    }

    /// The opacity is left to Windows.
    pub fn draw(&mut self, pose: &Pose) {
        let (width, scale) = (self.canvas.width, self.scale);
        let px = |size: f32| (size * scale).round() as usize;
        // Whole pixels, so the text stays sharp and in its place.
        let shift = ((1.0 - pose.place) * width as f32).round() as usize;
        let text_left = px(TEXT_LEFT + TEXT_WAY * (1.0 - pose.text));
        let (title_top, detail_top) = (px(TITLE_TOP), px(DETAIL_TOP));

        let mut picture = Vec::with_capacity(width * self.canvas.height);
        for y in 0..self.canvas.height {
            picture.resize(picture.len() + shift.min(width), 0);
            picture.extend((0..width.saturating_sub(shift)).map(|x| {
                let point = ((x as f32 + 0.5) / scale, (y as f32 + 0.5) / scale);
                let card = self.card(point);
                if card == 0.0 {
                    return 0;
                }
                let color = if point.0 < TEXT_LEFT {
                    self.sign(point, pose)
                } else {
                    let line = |mask: &TextMask, top: usize| {
                        let place = x.checked_sub(text_left).zip(y.checked_sub(top));
                        place.map_or(0.0, |(x, y)| mask.at(x, y)) * pose.text
                    };
                    let title = line(&self.title, title_top);
                    let detail = line(&self.detail, detail_top);
                    if title == 0.0 && detail == 0.0 && card == 1.0 {
                        return 0xff00_0000 | BACKGROUND;
                    }
                    let below = mix(color(BACKGROUND), color(TITLE_COLOR), title);
                    mix(below, color(DETAIL_COLOR), detail)
                };
                with_alpha(color, card)
            }));
        }
        self.canvas.pixels().copy_from_slice(&picture);
    }

    /// How much of a pixel belongs to the card.
    fn card(&self, point: (f32, f32)) -> f32 {
        let is_inside = |place: f32, size: f32, edge: f32| place > edge && place < size - edge;
        // Most pixels are far from the corners.
        if is_inside(point.0, WIDTH, RADIUS) && is_inside(point.1, HEIGHT, 1.0) {
            return 1.0;
        }
        coverage(distance_to_card(point, (WIDTH, HEIGHT), RADIUS) * self.scale)
    }

    /// The disc with the mark on the left.
    fn sign(&self, point: (f32, f32), pose: &Pose) -> Color {
        let background = color(BACKGROUND);
        let away = (point.0 - DISC_CENTER.0, point.1 - DISC_CENTER.1);
        let covered = |distance: f32| coverage(distance * self.scale);
        let disc = covered(away.0.hypot(away.1) - DISC_RADIUS * pose.disc);
        if disc == 0.0 {
            return background;
        }
        let below = mix(background, self.tint, disc * DISC_TINT);
        if pose.mark == 0.0 {
            return below;
        }
        let unit = MARK_SIZE / Mark::SIZE;
        let on_mark = |away: f32| away / unit + Mark::SIZE / 2.0;
        let place = (on_mark(away.0), on_mark(away.1));
        mix(
            below,
            self.tint,
            covered(self.mark.distance(place, pose.mark) * unit),
        )
    }
}
fn tint(kind: NoticeKind) -> u32 {
    match kind {
        NoticeKind::RecordingSaved | NoticeKind::ReplaySaved => SAVED,
        NoticeKind::MomentMarked => MARKED,
        // Also all problems.
        _ => STARTED,
    }
}

fn color(rgb: u32) -> Color {
    [16, 8, 0].map(|shift| (rgb >> shift & 0xff) as f32)
}

fn mix(below: Color, above: Color, amount: f32) -> Color {
    std::array::from_fn(|part| below[part] + (above[part] - below[part]) * amount)
}

/// Windows expects colors that are already multiplied with their alpha.
fn with_alpha(color: Color, alpha: f32) -> u32 {
    let [red, green, blue] = color.map(|part| (part * alpha + 0.5) as u32);
    let alpha = (alpha * 255.0 + 0.5) as u32;
    alpha << 24 | red << 16 | green << 8 | blue
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture() -> Picture {
        Picture::new(NoticeKind::ReplaySaved, "Tekrar kaydedildi", "Portal", 1.5).unwrap()
    }

    #[test]
    fn only_the_corners_and_the_margin_are_transparent() {
        let mut picture = picture();
        picture.draw(&Pose::RESTING);
        let (width, height) = (picture.canvas.width, picture.canvas.height);
        assert_eq!((width, height), (510, 102));
        let pixels = picture.canvas.pixels();
        let middle = height / 2 * width;
        assert_eq!(pixels[0], 0);
        assert_eq!(pixels[middle + 2], 0xff00_0000 | BACKGROUND);
        assert_eq!(pixels[middle + width - 1], 0);
        // The mark and the title have their full color somewhere.
        assert!(pixels.contains(&(0xff00_0000 | SAVED)));
        assert!(pixels.contains(&(0xff00_0000 | TITLE_COLOR)));
    }

    #[test]
    fn starts_outside() {
        let mut picture = picture();
        picture.draw(&Pose {
            place: 0.0,
            ..Pose::RESTING
        });
        assert!(picture.canvas.pixels().iter().all(|pixel| *pixel == 0));
    }

    #[test]
    fn colors_are_multiplied_with_their_alpha() {
        assert_eq!(with_alpha(color(0xff_8000), 1.0), 0xffff_8000);
        assert_eq!(with_alpha(color(0xff_8000), 0.5), 0x8080_4000);
    }
}
