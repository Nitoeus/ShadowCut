//! The moments that were marked during a recording, on the timeline.

use shadowcut_editor::{ClipEdit, Footage, Span};
use shadowcut_platform::marks_of;

/// The marks of all clips, as times in the footage.
pub fn read(footage: &Footage) -> Vec<i64> {
    let clips = footage.paths().zip(footage.spans());
    clips
        .flat_map(|(path, span)| in_footage(&marks_of(path), span))
        .collect()
}

fn in_footage(marks: &[i64], clip: Span) -> Vec<i64> {
    let times = marks.iter().map(|mark| clip.start + mark);
    times.filter(|&time| clip.contains(time)).collect()
}

/// Where the marks are on the timeline. Those in deleted parts are left out, and
/// those in duplicated ones are there twice.
pub fn on_timeline(edit: &ClipEdit, marks: &[i64]) -> Vec<i64> {
    let pieces = edit.placed().map(|(span, piece)| (span, piece.source));
    in_pieces(pieces, marks)
}

/// Each piece has its place on the timeline and its part of the footage.
fn in_pieces(pieces: impl Iterator<Item = (Span, Span)>, marks: &[i64]) -> Vec<i64> {
    pieces
        .flat_map(|(place, source)| {
            let inside = marks.iter().filter(move |&&mark| source.contains(mark));
            inside.map(move |mark| place.start + mark - source.start)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_follow_their_pictures() {
        let first = Span::between(0, 100);
        let second = Span::between(100, 300);
        let mut marks = in_footage(&[10, 90, 100], first);
        marks.extend(in_footage(&[50], second));
        assert_eq!(marks, [10, 90, 150]);

        // The second clip is first, the start of the other one is cut off, and
        // its end is there twice.
        let pieces = [
            (Span::between(0, 200), second),
            (Span::between(200, 250), Span::between(50, 100)),
            (Span::between(250, 300), Span::between(50, 100)),
        ];
        assert_eq!(in_pieces(pieces.into_iter(), &marks), [50, 240, 290]);
    }
}
