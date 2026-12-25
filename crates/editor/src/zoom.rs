use serde::{Deserialize, Serialize};
use shadowcut_media::Area;

use crate::crop::Crop;
use crate::spans::Span;

/// How long the picture takes to come closer, in microseconds.
const RAMP: i64 = 350_000;
/// A shorter zoom would only be a flicker.
pub const SHORTEST: i64 = 200_000;
pub const LOWEST_ZOOM: f32 = 1.1;
pub const HIGHEST_ZOOM: f32 = 5.0;
const FIRST_ZOOM: f32 = 2.0;

/// Shows a part of the picture larger for a while.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Zoom {
    pub span: Span,
    /// The part that is shown in the end.
    #[serde(flatten)]
    pub crop: Crop,
}

impl Zoom {
    fn ramp(&self) -> i64 {
        RAMP.min(self.span.length() / 3)
    }

    /// How far the picture came closer at a time, from 0 to 1.
    fn progress(&self, time: i64) -> f32 {
        let distance = (time - self.span.start).min(self.span.end - time);
        let part = (distance as f32 / self.ramp().max(1) as f32).clamp(0.0, 1.0);
        // Starts and stops softly.
        part * part * (3.0 - 2.0 * part)
    }

    fn area_at(&self, time: i64) -> Area {
        let (progress, target) = (self.progress(time), self.crop.area());
        let between = |from: f32, to: f32| from + (to - from) * progress;
        Area {
            x: between(0.0, target.x),
            y: between(0.0, target.y),
            width: between(1.0, target.width),
            height: between(1.0, target.height),
        }
    }
}

/// All zooms of a clip in order. They never overlap.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Zooms(Vec<Zoom>);

impl Zooms {
    pub fn iter(&self) -> impl Iterator<Item = &Zoom> {
        self.0.iter()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn get(&self, index: usize) -> Option<&Zoom> {
        self.0.get(index)
    }

    /// Adds a zoom to the middle of the picture, instead of others in this
    /// part. Returns its number.
    pub fn insert(&mut self, span: Span) -> Option<usize> {
        if span.length() < SHORTEST {
            return None;
        }
        self.0.retain(|zoom| zoom.span.within(span).is_empty());
        let index = self.0.partition_point(|zoom| zoom.span.start < span.start);
        let crop = Crop {
            factor: FIRST_ZOOM,
            ..Crop::default()
        };
        let zoom = Zoom { span, crop };
        self.0.insert(index, zoom);
        Some(index)
    }

    pub fn remove(&mut self, index: usize) {
        if index < self.0.len() {
            self.0.remove(index);
        }
    }

    /// Moves the picture below the frame, in fractions of the frame.
    pub fn pan(&mut self, index: usize, x: f32, y: f32) {
        if let Some(zoom) = self.0.get_mut(index) {
            zoom.crop.pan(x, y);
        }
    }

    pub fn set_factor(&mut self, index: usize, factor: f32) {
        if let Some(zoom) = self.0.get_mut(index) {
            zoom.crop.factor = factor.clamp(LOWEST_ZOOM, HIGHEST_ZOOM);
        }
    }

    /// Comes closer to a place of the frame, which stays where it is.
    pub fn enlarge(&mut self, index: usize, times: f32, place: (f32, f32)) {
        if let Some(zoom) = self.0.get_mut(index) {
            let factor = (zoom.crop.factor * times).clamp(LOWEST_ZOOM, HIGHEST_ZOOM);
            zoom.crop.enlarge(factor, place);
        }
    }

    /// Chooses the part like [`Crop::place`], and leaves out what stays.
    pub fn set_place(&mut self, index: usize, across: Option<f32>, down: Option<f32>) {
        if let Some(zoom) = self.0.get_mut(index) {
            zoom.crop.set_place(across, down);
        }
    }

    /// Shows the middle as close as at first.
    pub fn reset(&mut self, index: usize) {
        self.set_factor(index, FIRST_ZOOM);
        self.set_place(index, Some(0.5), Some(0.5));
    }

    /// Where a zoom can be, between its neighbors and the edges of the picture.
    pub fn room(&self, index: usize, limits: Span) -> Span {
        let before = index.checked_sub(1).and_then(|index| self.get(index));
        let after = self.get(index + 1);
        Span {
            start: before.map_or(limits.start, |zoom| zoom.span.end.max(limits.start)),
            end: after.map_or(limits.end, |zoom| zoom.span.start.min(limits.end)),
        }
    }

    /// Lets a zoom start at another time, as long as before.
    pub fn move_to(&mut self, index: usize, start: i64, limits: Span) {
        let room = self.room(index, limits);
        if let Some(zoom) = self.0.get_mut(index) {
            let length = zoom.span.within(limits).length();
            if length >= SHORTEST {
                let start = start.min(room.end - length).max(room.start);
                zoom.span = Span::between(start, start + length);
            }
        }
    }

    /// Moves the start or the end of a zoom, up to its neighbors and the edges
    /// of the picture.
    pub fn resize(&mut self, index: usize, is_end: bool, time: i64, limits: Span) {
        let Span {
            start: earliest,
            end: latest,
        } = self.room(index, limits);
        if let Some(zoom) = self.0.get_mut(index) {
            let Span { start, end } = zoom.span;
            // A divided zoom may begin or end outside of the picture. Enough of
            // it must stay inside, or it could not be seen or grabbed anymore.
            if is_end {
                let first = (limits.start + SHORTEST).min(latest).max(start + SHORTEST);
                zoom.span.end = time.min(latest).max(first);
            } else {
                let last = (limits.end - SHORTEST).max(earliest).min(end - SHORTEST);
                zoom.span.start = time.max(earliest).min(last);
            }
        }
    }

    /// The part of the picture that is shown at a time.
    pub fn area_at(&self, time: i64) -> Area {
        let zoom = self.iter().find(|zoom| zoom.span.contains(time));
        zoom.map_or(Area::WHOLE, |zoom| zoom.area_at(time))
    }

    /// The nearest time at which a zoom is complete, or the same time if it
    /// already is.
    pub fn complete_at(&self, index: usize, time: i64) -> Option<i64> {
        let zoom = self.get(index)?;
        let (start, end) = (zoom.span.start + zoom.ramp(), zoom.span.end - zoom.ramp());
        Some(time.clamp(start, end))
    }

    /// When the picture moves next, if a new one is needed every `step`.
    pub(crate) fn next_change(&self, time: i64, step: i64) -> Option<i64> {
        let zoom = self.iter().find(|zoom| zoom.span.end > time)?;
        let Span { start, end } = zoom.span;
        let (closer, farther) = (start + zoom.ramp(), end - zoom.ramp());
        Some(if time < start {
            start
        } else if time < closer {
            (time + step).min(closer)
        } else if time < farther {
            farther
        } else {
            (time + step).min(end)
        })
    }

    /// Whether the picture moves at a time.
    pub(crate) fn is_moving(&self, time: i64) -> bool {
        self.iter().any(|zoom| {
            zoom.span.contains(time) && {
                let distance = (time - zoom.span.start).min(zoom.span.end - time);
                distance < zoom.ramp()
            }
        })
    }

    /// Whether they are in order and make sense.
    pub(crate) fn are_valid(&self) -> bool {
        let is_valid = |zoom: &Zoom| {
            zoom.span.length() >= SHORTEST && zoom.crop.is_valid(LOWEST_ZOOM..=HIGHEST_ZOOM)
        };
        self.iter().all(is_valid)
            && self
                .0
                .windows(2)
                .all(|pair| pair[0].span.end <= pair[1].span.start)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: i64 = 1_000_000;

    fn seconds(start: i64, end: i64) -> Span {
        Span {
            start: start * SECOND,
            end: end * SECOND,
        }
    }

    fn zooms(spans: &[Span]) -> Zooms {
        let mut zooms = Zooms::default();
        for &span in spans {
            zooms.insert(span);
        }
        zooms
    }

    #[test]
    fn comes_closer_and_goes_back() {
        let zooms = zooms(&[seconds(2, 6)]);
        for time in [0, 2 * SECOND, 6 * SECOND, 9 * SECOND] {
            assert_eq!(zooms.area_at(time), Area::WHOLE, "{time}");
        }
        let half = Area {
            x: 0.25,
            y: 0.25,
            width: 0.5,
            height: 0.5,
        };
        for time in [2 * SECOND + RAMP, 4 * SECOND, 6 * SECOND - RAMP] {
            assert_eq!(zooms.area_at(time), half, "{time}");
        }
        let width = zooms.area_at(2 * SECOND + RAMP / 2).width;
        assert!((width - 0.75).abs() < 0.001, "{width}");
    }

    #[test]
    fn stays_inside_of_the_picture() {
        let mut zooms = zooms(&[seconds(0, 4)]);
        zooms.pan(0, 5.0, -5.0);
        let area = zooms.area_at(2 * SECOND);
        assert_eq!((area.x, area.y), (0.0, 0.5));
        // Farther movements were not collected, so going back works at once.
        zooms.pan(0, -0.5, 0.0);
        assert_eq!(zooms.area_at(2 * SECOND).x, 0.25);
    }

    #[test]
    fn replaces_zooms_in_the_same_part() {
        let mut zooms = zooms(&[seconds(0, 2), seconds(4, 6), seconds(8, 9)]);
        assert_eq!(zooms.insert(seconds(2, 5)), Some(1));
        let spans: Vec<_> = zooms.iter().map(|zoom| zoom.span).collect();
        assert_eq!(spans, [seconds(0, 2), seconds(2, 5), seconds(8, 9)]);
        assert_eq!(zooms.insert(Span { start: 0, end: 10 }), None);
        assert!(zooms.are_valid());
    }

    #[test]
    fn keeps_neighbors_apart_when_resizing() {
        let mut zooms = zooms(&[seconds(0, 2), seconds(4, 6)]);
        zooms.resize(1, false, 0, seconds(0, 10));
        assert_eq!(zooms.get(1).unwrap().span, seconds(2, 6));
        zooms.resize(0, true, 5 * SECOND, seconds(0, 10));
        assert_eq!(zooms.get(0).unwrap().span, seconds(0, 2));
        zooms.resize(1, true, 99 * SECOND, seconds(0, 10));
        assert_eq!(zooms.get(1).unwrap().span, seconds(2, 10));
        zooms.resize(1, true, 0, seconds(0, 10));
        assert_eq!(zooms.get(1).unwrap().span.length(), SHORTEST);
    }

    #[test]
    fn moves_between_its_neighbors() {
        let mut zooms = zooms(&[seconds(0, 2), seconds(4, 6), seconds(9, 10)]);
        zooms.move_to(1, 5 * SECOND, seconds(0, 10));
        assert_eq!(zooms.get(1).unwrap().span, seconds(5, 7));
        zooms.move_to(1, 0, seconds(0, 10));
        assert_eq!(zooms.get(1).unwrap().span, seconds(2, 4));
        zooms.move_to(1, 99 * SECOND, seconds(0, 10));
        assert_eq!(zooms.get(1).unwrap().span, seconds(7, 9));
        assert!(zooms.are_valid());
    }

    #[test]
    fn finds_its_place_again() {
        let mut zooms = zooms(&[seconds(0, 4)]);
        assert_eq!(zooms.get(0).unwrap().crop.place(), (0.5, 0.5));
        zooms.set_factor(0, 4.0);
        zooms.set_place(0, Some(1.0), None);
        zooms.set_place(0, None, Some(0.25));
        let (across, down) = zooms.get(0).unwrap().crop.place();
        assert!((across - 1.0).abs() < 0.001 && (down - 0.25).abs() < 0.001);
        assert_eq!(zooms.area_at(2 * SECOND).x, 0.75);
        assert!(zooms.are_valid());
    }

    #[test]
    fn keeps_a_divided_zoom_inside_of_its_picture() {
        let mut zooms = zooms(&[seconds(1, 4)]);
        zooms.resize(0, true, 0, seconds(2, 9));
        assert_eq!(zooms.get(0).unwrap().span.end, 2 * SECOND + SHORTEST);
        zooms.resize(0, true, 4 * SECOND, seconds(2, 9));
        zooms.resize(0, false, 9 * SECOND, seconds(0, 3));
        assert_eq!(zooms.get(0).unwrap().span.start, 3 * SECOND - SHORTEST);
        assert!(zooms.are_valid());
    }

    #[test]
    fn asks_for_pictures_only_while_moving() {
        let zooms = zooms(&[seconds(1, 3)]);
        let mut time = 0;
        let mut times = Vec::new();
        while let Some(next) = zooms.next_change(time, 100_000) {
            assert!(next > time);
            time = next;
            times.push(next);
        }
        assert_eq!(times.first(), Some(&SECOND));
        assert_eq!(times.last(), Some(&(3 * SECOND)));
        assert!(times.contains(&(SECOND + RAMP)) && times.contains(&(3 * SECOND - RAMP)));
        assert_eq!(times.len(), 1 + 4 + 1 + 4);
        assert!(!zooms.is_moving(2 * SECOND) && zooms.is_moving(SECOND + 1));
    }
}
