//! Smooth shapes, described by the distance to their edge.

use shadowcut_protocol::NoticeKind;

type Point = (f32, f32);

/// The sign of a message: lines on a square of [`Mark::SIZE`], drawn with a pen.
pub struct Mark {
    lines: &'static [&'static [Point]],
    pen: f32,
}

const CHECK: Mark = Mark {
    lines: &[&[(5.0, 12.5), (9.5, 17.0), (19.0, 7.5)]],
    pen: 2.8,
};
const DOT: Mark = Mark {
    lines: &[&[(12.0, 12.0), (12.0, 12.0)]],
    pen: 11.0,
};
const BOOKMARK: Mark = Mark {
    lines: &[&[
        (7.0, 5.0),
        (17.0, 5.0),
        (17.0, 19.0),
        (12.0, 15.0),
        (7.0, 19.0),
        (7.0, 5.0),
    ]],
    pen: 2.6,
};
const WARNING: Mark = Mark {
    lines: &[&[(12.0, 5.5), (12.0, 13.0)], &[(12.0, 18.0), (12.0, 18.0)]],
    pen: 3.0,
};

impl Mark {
    pub const SIZE: f32 = 24.0;

    pub fn of(kind: NoticeKind) -> &'static Self {
        match kind {
            NoticeKind::RecordingStarted => &DOT,
            NoticeKind::RecordingSaved | NoticeKind::ReplaySaved => &CHECK,
            NoticeKind::MomentMarked => &BOOKMARK,
            // All others are problems.
            _ => &WARNING,
        }
    }

    /// The distance to the edge of what the pen has drawn, negative inside.
    /// `progress` goes from 0 to 1.
    pub fn distance(&self, point: Point, progress: f32) -> f32 {
        // The pen comes down first, so a dot grows too.
        let pen = self.pen * (progress * 3.0).min(1.0);
        let nearest = self
            .lines
            .iter()
            .map(|line| distance_to_line(point, line, progress))
            .fold(f32::INFINITY, f32::min);
        nearest - pen / 2.0
    }
}

/// The distance to the first part of a line with several corners.
fn distance_to_line(point: Point, line: &[Point], progress: f32) -> f32 {
    let length = |from: Point, to: Point| (to.0 - from.0).hypot(to.1 - from.1);
    let whole: f32 = line.windows(2).map(|ends| length(ends[0], ends[1])).sum();
    let mut left = whole * progress;
    let mut nearest = f32::INFINITY;
    for ends in line.windows(2) {
        let (from, to) = (ends[0], ends[1]);
        let full = length(from, to);
        let part = if full > 0.0 {
            (left / full).min(1.0)
        } else {
            0.0
        };
        let end = (
            from.0 + (to.0 - from.0) * part,
            from.1 + (to.1 - from.1) * part,
        );
        nearest = nearest.min(distance_to_segment(point, from, end));
        left -= full;
        if left <= 0.0 {
            break;
        }
    }
    nearest
}

fn distance_to_segment(point: Point, from: Point, to: Point) -> f32 {
    let (along, away) = (
        (to.0 - from.0, to.1 - from.1),
        (point.0 - from.0, point.1 - from.1),
    );
    let square = along.0 * along.0 + along.1 * along.1;
    let place = if square > 0.0 {
        ((away.0 * along.0 + away.1 * along.1) / square).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (away.0 - along.0 * place).hypot(away.1 - along.1 * place)
}

/// The distance to a rectangle with round corners that starts at zero.
pub fn distance_to_card(point: Point, (width, height): (f32, f32), radius: f32) -> f32 {
    let beyond = |place: f32, size: f32| (place - size / 2.0).abs() - size / 2.0 + radius;
    let (x, y) = (beyond(point.0, width), beyond(point.1, height));
    x.max(0.0).hypot(y.max(0.0)) + x.max(y).min(0.0) - radius
}

/// How much of a pixel is covered, if the edge is this many pixels away.
pub fn coverage(distance: f32) -> f32 {
    (0.5 - distance).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_has_round_corners() {
        let distance = |x, y| distance_to_card((x, y), (100.0, 40.0), 10.0);
        assert_eq!(distance(50.0, 0.0), 0.0);
        assert_eq!(distance(50.0, 20.0), -20.0);
        assert_eq!(distance(105.0, 20.0), 5.0);
        assert!(distance(0.0, 0.0) > 4.0);
    }

    #[test]
    fn a_mark_is_drawn_from_its_start() {
        let end = (19.0, 7.5);
        assert!(CHECK.distance(end, 0.5) > 1.0);
        assert!(CHECK.distance(end, 1.0) < 0.0);
        assert!(CHECK.distance((5.0, 12.5), 0.5) < 0.0);
        assert!(DOT.distance((15.0, 12.0), 0.1) > 0.0);
        assert!(DOT.distance((15.0, 12.0), 1.0) < 0.0);
    }
}
