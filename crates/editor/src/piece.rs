use serde::{Deserialize, Serialize};

use crate::spans::Span;
use crate::style::Style;
use crate::zoom::Zooms;

/// A part of the picture. The pictures follow each other without gaps, so only
/// their order decides where one starts.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PicturePiece {
    pub id: u32,
    /// The part of the footage that is shown.
    pub source: Span,
    /// In times of the footage, so they stay with what they enlarge.
    pub zooms: Zooms,
    /// Drafts from before have none.
    #[serde(default)]
    pub style: Style,
}

/// A part of one sound, anywhere on the timeline.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SoundPiece {
    pub id: u32,
    /// The picture it belongs to.
    pub link: u32,
    /// Where it starts on the timeline.
    pub start: i64,
    /// The part of the footage that is heard.
    pub source: Span,
    /// 1 leaves the sound as it is.
    pub volume: f32,
    /// How long it takes to become loud, and silent again.
    pub fade_in: i64,
    pub fade_out: i64,
    /// How much of each fade was cut off, so a divided fade continues where the
    /// other piece ends.
    #[serde(default)]
    pub(crate) fade_in_cut: i64,
    #[serde(default)]
    pub(crate) fade_out_cut: i64,
}

impl SoundPiece {
    pub fn new(id: u32, link: u32, start: i64, source: Span) -> Self {
        Self {
            id,
            link,
            start,
            source,
            volume: 1.0,
            fade_in: 0,
            fade_out: 0,
            fade_in_cut: 0,
            fade_out_cut: 0,
        }
    }

    /// Lets it start or end softly, or at once with a length of 0.
    pub fn set_fade(&mut self, is_end: bool, length: i64) {
        if is_end {
            (self.fade_out, self.fade_out_cut) = (length, 0);
        } else {
            (self.fade_in, self.fade_in_cut) = (length, 0);
        }
    }

    /// How much of its fades is heard in this piece.
    pub fn heard_fades(&self) -> (i64, i64) {
        let length = self.source.length();
        (
            (self.fade_in - self.fade_in_cut).clamp(0, length),
            (self.fade_out - self.fade_out_cut).clamp(0, length),
        )
    }

    /// Where it is on the timeline.
    pub fn span(&self) -> Span {
        Span {
            start: self.start,
            end: self.start + self.source.length(),
        }
    }

    /// Moves the start on the timeline. What is heard at a time stays the same.
    pub(crate) fn start_at(&mut self, time: i64) {
        self.source.start += time - self.start;
        self.start = time;
    }

    /// Like [`Self::start_at`], for the end.
    pub(crate) fn end_at(&mut self, time: i64) {
        self.source.end = self.source.start + time - self.start;
    }

    /// Leaves out everything before a time. The rest sounds as before.
    pub(crate) fn cut_before(&mut self, time: i64) {
        let cut = self.fade_in_cut + time - self.start;
        self.start_at(time);
        if cut < self.fade_in {
            self.fade_in_cut = cut;
        } else {
            self.set_fade(false, 0);
        }
    }

    /// Like [`Self::cut_before`], for everything behind a time.
    pub(crate) fn cut_behind(&mut self, time: i64) {
        let cut = self.fade_out_cut + self.span().end - time;
        self.end_at(time);
        if cut < self.fade_out {
            self.fade_out_cut = cut;
        } else {
            self.set_fade(true, 0);
        }
    }

    /// How loud it is at a time of the timeline, from its volume and fades.
    pub fn loudness(&self, time: i64) -> f32 {
        let span = self.span();
        let part =
            |distance: i64, fade: i64| (distance as f32 / fade.max(1) as f32).clamp(0.0, 1.0);
        let fade_in = part(time - span.start + 1 + self.fade_in_cut, self.fade_in);
        let fade_out = part(span.end - time + self.fade_out_cut, self.fade_out);
        self.volume * fade_in.min(fade_out)
    }
}

/// Names a piece on the timeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Item {
    Picture(u32),
    /// The number of the sound and the piece.
    Sound(usize, u32),
}
