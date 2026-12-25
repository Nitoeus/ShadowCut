use shadowcut_media::{Area, Look};

use crate::edit::ClipEdit;
use crate::spans::Span;
use crate::style::Style;
use crate::zoom::Zooms;

/// The pictures of the new clip, one after another.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Playlist {
    parts: Vec<Part>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    /// What is shown of the footage.
    pub source: Span,
    /// Where it starts on the timeline.
    pub start: i64,
    pub zooms: Zooms,
    pub style: Style,
}

impl Part {
    pub fn end(&self) -> i64 {
        self.start + self.source.length()
    }

    /// Converts a time of the footage to one of the timeline.
    pub fn on_timeline(&self, source: i64) -> i64 {
        self.start + source - self.source.start
    }

    /// Which part of the picture is shown at a time of the footage, and how. A
    /// zoom enlarges what is already in its place.
    pub(crate) fn shown_at(&self, source: i64) -> (Area, Look) {
        let area = self.style.crop.area().part(self.zooms.area_at(source));
        (area, self.style.look_at(self.source, source))
    }

    /// When it moves or fades on, if a new picture is needed every `step`.
    pub(crate) fn next_change(&self, source: i64, step: i64) -> Option<i64> {
        let zoom = self.zooms.next_change(source, step);
        let fade = self.style.next_change(self.source, source, step);
        zoom.into_iter().chain(fade).min()
    }

    /// Whether it moves or fades at a time.
    pub(crate) fn is_changing(&self, source: i64) -> bool {
        self.zooms.is_moving(source) || self.style.is_fading(self.source, source)
    }
}

impl Playlist {
    pub fn new(edit: &ClipEdit) -> Self {
        let parts = edit.placed().map(|(span, piece)| Part {
            source: piece.source,
            start: span.start,
            zooms: piece.zooms.clone(),
            style: piece.style,
        });
        Self {
            parts: parts.collect(),
        }
    }

    pub fn parts(&self) -> &[Part] {
        &self.parts
    }

    pub fn length(&self) -> i64 {
        self.parts.last().map_or(0, Part::end)
    }

    /// What is shown at a time of the timeline, and its time in the footage.
    /// After the end, the last picture remains.
    pub fn at(&self, time: i64) -> Option<(&Part, i64)> {
        let index = self.parts.partition_point(|part| part.end() <= time);
        let part = self.parts.get(index).or(self.parts.last())?;
        let source = part.source.start + (time - part.start).max(0);
        Some((part, source.min(part.source.end - 1)))
    }

    /// The parts of the footage without divisions that change nothing.
    pub(crate) fn joined(&self) -> Vec<Part> {
        let mut joined: Vec<Part> = Vec::new();
        for part in &self.parts {
            match joined.last_mut() {
                Some(last) if last.source.end == part.source.start => {
                    last.source.end = part.source.end;
                }
                _ => joined.push(part.clone()),
            }
        }
        joined
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn playlist() -> Playlist {
        let part = |start, from, to| Part {
            source: Span {
                start: from,
                end: to,
            },
            start,
            zooms: Zooms::default(),
            style: Style::default(),
        };
        Playlist {
            parts: vec![part(0, 50, 60), part(10, 10, 15), part(15, 15, 35)],
        }
    }

    #[test]
    fn finds_the_picture_at_a_time() {
        let playlist = playlist();
        assert_eq!(playlist.length(), 35);
        let times = [
            (-3, 50),
            (0, 50),
            (9, 59),
            (10, 10),
            (15, 15),
            (34, 34),
            (99, 34),
        ];
        for (time, source) in times {
            assert_eq!(playlist.at(time).unwrap().1, source, "{time}");
        }
        assert!(Playlist::default().at(0).is_none());
    }

    #[test]
    fn joins_parts_that_were_only_divided() {
        let joined = playlist().joined();
        assert_eq!(joined.len(), 2);
        assert_eq!(joined[1].source, Span { start: 10, end: 35 });
        assert_eq!(joined[1].end(), 35);
    }
}
