use shadowcut_editor::Span;

const SECOND: i64 = 1_000_000;
/// The closest look at a clip.
const SHORTEST: i64 = SECOND / 5;
/// Distances between the labels of the ruler.
const TICK_STEPS: [i64; 15] = [
    SECOND / 20,
    SECOND / 10,
    SECOND / 5,
    SECOND / 2,
    SECOND,
    2 * SECOND,
    5 * SECOND,
    10 * SECOND,
    15 * SECOND,
    30 * SECOND,
    60 * SECOND,
    120 * SECOND,
    300 * SECOND,
    600 * SECOND,
    1800 * SECOND,
];

/// The part of the timeline that is visible. Positions on the screen are
/// fractions of its width.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct View {
    /// How far the timeline goes, with some room behind the last piece.
    length: i64,
    span: Span,
}

/// Pieces can be moved and extended into the room behind the last one.
fn with_room(content: i64) -> i64 {
    content + (content / 12).max(SECOND / 2)
}

impl View {
    /// Shows everything up to the end of the last piece.
    pub fn new(content: i64) -> Self {
        let length = with_room(content);
        Self {
            length,
            span: Span {
                start: 0,
                end: length,
            },
        }
    }

    /// Shows everything at once.
    pub fn fit(&mut self, content: i64) {
        *self = Self::new(content);
    }

    /// Adapts to pieces that changed. What is visible stays where it is.
    pub fn set_content(&mut self, content: i64) {
        self.length = with_room(content).max(self.span.end);
    }

    pub fn span(&self) -> Span {
        self.span
    }

    /// How close the look is, from 0 for everything to 1.
    pub fn scale(&self) -> f32 {
        let closest = self.closest();
        let part = |length: i64| (self.length as f64 / length as f64).ln();
        if closest >= self.length {
            return 0.0;
        }
        (part(self.span.length()) / part(closest)) as f32
    }

    /// The opposite of [`Self::scale`]. The time at `fraction` stays in place.
    pub fn set_scale(&mut self, scale: f32, fraction: f32) {
        let closest = self.closest() as f64 / self.length as f64;
        let length = self.length as f64 * closest.powf(f64::from(scale.clamp(0.0, 1.0)));
        self.zoom_to(length.round() as i64, fraction);
    }

    fn closest(&self) -> i64 {
        SHORTEST.min(self.length)
    }

    pub fn is_whole(&self) -> bool {
        self.span.length() == self.length
    }

    /// Outside of 0 to 1 for times that are not visible.
    pub fn to_fraction(&self, time: i64) -> f32 {
        ((time - self.span.start) as f64 / self.span.length() as f64) as f32
    }

    /// Also works outside of the timeline, where the mouse may go.
    pub fn time_at(&self, fraction: f32) -> i64 {
        self.span.start + (self.span.length() as f64 * f64::from(fraction)) as i64
    }

    /// Shows less or more, while the time at `fraction` stays where it is.
    pub fn zoom(&mut self, factor: f32, fraction: f32) {
        let length = (self.span.length() as f64 / f64::from(factor)) as i64;
        self.zoom_to(length, fraction);
    }

    fn zoom_to(&mut self, length: i64, fraction: f32) {
        let fixed = self.time_at(fraction).clamp(0, self.length);
        let length = length.clamp(self.closest(), self.length);
        let start = fixed - (length as f64 * f64::from(fraction)) as i64;
        self.show(start, length);
    }

    /// Moves by a fraction of the visible part.
    pub fn scroll(&mut self, fraction: f32) {
        let length = self.span.length();
        let distance = (length as f64 * f64::from(fraction)) as i64;
        self.show(self.span.start + distance, length);
    }

    /// Moves so that a time becomes visible. Returns whether that was necessary.
    pub fn follow(&mut self, time: i64) -> bool {
        if self.is_whole() || (self.span.start..=self.span.end).contains(&time) {
            return false;
        }
        let length = self.span.length();
        self.show(time - length / 10, length);
        true
    }

    /// Where the visible part starts and how long it is, as fractions of the
    /// whole timeline.
    pub fn in_clip(&self) -> (f32, f32) {
        (
            self.to_clip_fraction(self.span.start),
            self.to_clip_fraction(self.span.length()),
        )
    }

    /// Where a time is in the whole timeline.
    pub fn to_clip_fraction(&self, time: i64) -> f32 {
        (time as f64 / self.length as f64) as f32
    }

    /// Positions and labels for the ruler, at most about `most` of them.
    pub fn ticks(&self, most: usize) -> Vec<(f32, String)> {
        let widest = self.span.length() / most.max(1) as i64;
        let step = TICK_STEPS
            .into_iter()
            .find(|&step| step >= widest)
            .unwrap_or(TICK_STEPS[TICK_STEPS.len() - 1]);
        let first = self.span.start.div_ceil_to(step);
        (first..=self.span.end)
            .step_by(step as usize)
            .map(|time| (self.to_fraction(time), tick_label(time, step)))
            .collect()
    }

    fn show(&mut self, start: i64, length: i64) {
        let start = start.clamp(0, self.length - length);
        self.span = Span {
            start,
            end: start + length,
        };
    }
}

trait CeilTo {
    /// The next multiple of `step`.
    fn div_ceil_to(self, step: Self) -> Self;
}

impl CeilTo for i64 {
    fn div_ceil_to(self, step: Self) -> Self {
        (self + step - 1) / step * step
    }
}

/// Such as `1:05`, with the digits after the point that the step needs.
fn tick_label(time: i64, step: i64) -> String {
    let decimals = match step {
        _ if step >= SECOND => 0,
        _ if step >= SECOND / 10 => 1,
        _ => 2,
    };
    exact_clock(time, decimals)
}

/// Such as `1:02:03.4`. Digits that do not fit are cut off, like on a clock.
pub fn exact_clock(micros: i64, decimals: u32) -> String {
    let clock = crate::app::clock((micros / SECOND) as u64);
    if decimals == 0 {
        return clock;
    }
    let fraction = micros % SECOND / 10_i64.pow(6 - decimals);
    format!("{clock}.{fraction:0width$}", width = decimals as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Without the room at the end, which makes numbers hard to read.
    fn view(seconds: i64) -> View {
        let length = seconds * SECOND;
        View {
            length,
            span: Span {
                start: 0,
                end: length,
            },
        }
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn converts_between_time_and_position() {
        let mut view = view(100);
        assert!(close(view.to_fraction(25 * SECOND), 0.25));
        assert_eq!(view.time_at(0.5), 50 * SECOND);
        assert_eq!(view.time_at(1.5), 150 * SECOND);
        view.zoom(4.0, 0.5);
        assert!(close(view.to_fraction(50 * SECOND), 0.5));
        assert!(view.to_fraction(0) < 0.0);
    }

    #[test]
    fn keeps_the_pointed_time_while_zooming() {
        let mut view = view(100);
        view.zoom(2.0, 0.25);
        assert_eq!(view.time_at(0.25), 25 * SECOND);
        view.zoom(1.5, 0.8);
        view.zoom(0.001, 0.3);
        assert!(view.is_whole());
        view.zoom(1e9, 1.0);
        assert_eq!(view.span().length(), SHORTEST);
        assert_eq!(view.span().end, 100 * SECOND);
    }

    #[test]
    fn keeps_what_is_visible_when_pieces_change() {
        let mut view = View::new(100 * SECOND);
        let before = view.span();
        assert!(before.end > 100 * SECOND);
        view.set_content(50 * SECOND);
        assert_eq!(view.span(), before);
        view.set_content(500 * SECOND);
        assert!(view.span() == before && !view.is_whole());
        view.fit(50 * SECOND);
        assert!(view.is_whole() && view.span().end < 60 * SECOND);
    }

    #[test]
    fn chooses_the_scale_evenly() {
        let mut view = view(200);
        assert!(close(view.scale(), 0.0));
        for scale in [0.5, 1.0, 0.25] {
            view.set_scale(scale, 0.5);
            assert!(close(view.scale(), scale), "{scale}");
        }
        view.set_scale(1.0, 0.0);
        assert_eq!(view.span().length(), SHORTEST);
        view.set_scale(0.0, 0.0);
        assert!(view.is_whole());
    }

    #[test]
    fn stays_inside_the_timeline() {
        let mut view = view(10);
        view.zoom(2.0, 0.0);
        view.scroll(-3.0);
        assert_eq!(view.span().start, 0);
        view.scroll(30.0);
        assert_eq!(view.span().end, 10 * SECOND);
        assert!(view.follow(SECOND));
        assert!(!view.follow(SECOND));
    }

    #[test]
    fn labels_the_ruler_with_round_times() {
        let view = view(30);
        let labels: Vec<_> = view.ticks(6).into_iter().map(|(_, label)| label).collect();
        assert_eq!(
            labels,
            ["0:00", "0:05", "0:10", "0:15", "0:20", "0:25", "0:30"]
        );
        assert_eq!(tick_label(1_500_000, SECOND / 2), "0:01.5");
    }

    #[test]
    fn formats_exact_times() {
        assert_eq!(exact_clock(62_345_678, 2), "1:02.34");
        assert_eq!(exact_clock(999_999, 1), "0:00.9");
    }
}
