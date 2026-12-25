//! How a message moves, without knowing how it is drawn.

use std::time::Duration;

/// How long a message takes to come in, and to leave.
pub const ENTER: Duration = Duration::from_millis(800);
pub const LEAVE: Duration = Duration::from_millis(280);

/// Everything that changes during the animation. 1 is the final state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    /// 0 is outside of the screen.
    pub place: f32,
    pub opacity: f32,
    /// The size of the disc behind the mark. Grows a little too far first.
    pub disc: f32,
    /// How much of the mark is drawn.
    pub mark: f32,
    pub text: f32,
}

impl Pose {
    pub const RESTING: Self = Self {
        place: 1.0,
        opacity: 1.0,
        disc: 1.0,
        mark: 1.0,
        text: 1.0,
    };

    pub fn entering(elapsed: Duration) -> Self {
        let part = |from: f32, to: f32| part_of(elapsed, from, to);
        Self {
            place: slow_down(part(0.0, 0.42)),
            opacity: part(0.0, 0.2),
            disc: 0.4 + 0.6 * swing(part(0.15, 0.58)),
            mark: slow_down(part(0.42, 0.78)),
            text: slow_down(part(0.17, 0.55)),
        }
    }

    pub fn leaving(elapsed: Duration) -> Self {
        let gone = part_of(elapsed, 0.0, LEAVE.as_secs_f32());
        Self {
            place: 1.0 - 0.6 * gone * gone,
            opacity: 1.0 - gone,
            ..Self::RESTING
        }
    }
}

fn part_of(elapsed: Duration, from: f32, to: f32) -> f32 {
    ((elapsed.as_secs_f32() - from) / (to - from)).clamp(0.0, 1.0)
}

fn slow_down(part: f32) -> f32 {
    1.0 - (1.0 - part).powi(3)
}

/// Goes about a tenth too far and comes back.
fn swing(part: f32) -> f32 {
    const PULL: f32 = 1.7;
    let left = part - 1.0;
    1.0 + (PULL + 1.0) * left.powi(3) + PULL * left.powi(2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comes_to_rest_and_leaves() {
        let start = Pose::entering(Duration::ZERO);
        assert_eq!((start.place, start.opacity, start.mark), (0.0, 0.0, 0.0));
        assert_eq!(Pose::entering(ENTER), Pose::RESTING);
        assert_eq!(Pose::leaving(Duration::ZERO), Pose::RESTING);
        assert_eq!(Pose::leaving(LEAVE).opacity, 0.0);
    }
}
