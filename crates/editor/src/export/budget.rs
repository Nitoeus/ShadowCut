//! Divides the largest size of a file among its picture and sound.

use shadowcut_media::{VideoCodec, VideoSettings};

const LOWEST_SOUND: u64 = 48_000;
const HIGHEST_SOUND: u64 = 160_000;
/// Below this, nothing can be recognized anymore.
const LOWEST_VIDEO: u64 = 150_000;
/// What the file needs to list its pictures and sounds, per second.
const LISTS: u64 = 14_000;
/// What a picture needs for every pixel to look decent.
const BITS_PER_PIXEL: f64 = 0.04;
/// Tried in this order: movement matters more than details, up to a point.
const STEPS: [(u32, u32); 9] = [
    (2160, 60),
    (1440, 60),
    (1080, 60),
    (720, 60),
    (720, 30),
    (540, 30),
    (480, 30),
    (360, 30),
    (270, 30),
];

/// Bits per second.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Budget {
    pub video: u64,
    pub sound: u64,
}

impl Budget {
    /// Nothing if a clip of this many microseconds cannot be that small.
    pub fn new(length: i64, bytes: u64) -> Option<Self> {
        let seconds = length.max(1) as f64 / 1e6;
        let all = ((bytes * 8) as f64 / seconds) as u64;
        let sound = (all / 10).clamp(LOWEST_SOUND, HIGHEST_SOUND);
        let video = all.checked_sub(sound + LISTS)?;
        (video >= LOWEST_VIDEO).then_some(Self { video, sound })
    }

    /// Makes the picture as small as it must be. Every player and browser knows
    /// H.264, which matters for files to share.
    pub fn limit(self, original: VideoSettings) -> VideoSettings {
        let bitrate = original.bitrate.min(self.video);
        let fitting = |&(height, fps): &(u32, u32)| {
            let height = height.min(original.height);
            VideoSettings {
                codec: VideoCodec::H264,
                width: even(original.width * height / original.height.max(1)),
                height: even(height),
                fps: original.fps.min(fps),
                bitrate,
            }
        };
        let is_enough = |settings: &VideoSettings| {
            let pixels = f64::from(settings.width) * f64::from(settings.height);
            // Quiet recordings need less than that even in their original size.
            bitrate == original.bitrate
                || bitrate as f64 >= pixels * f64::from(settings.fps) * BITS_PER_PIXEL
        };
        let is_possible =
            |settings: &VideoSettings| settings.width <= VideoCodec::H264.largest_side();
        let mut steps = STEPS.iter().map(fitting).filter(is_possible);
        steps
            .find(is_enough)
            .unwrap_or_else(|| fitting(&STEPS[STEPS.len() - 1]))
    }
}

/// The encoder only takes even sizes.
pub(super) fn even(length: u32) -> u32 {
    (length / 2 * 2).max(2)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: i64 = 1_000_000;
    const MEGABYTE: u64 = 1_000_000;

    fn recording() -> VideoSettings {
        VideoSettings {
            codec: VideoCodec::Hevc,
            width: 2560,
            height: 1440,
            fps: 120,
            bitrate: 40_000_000,
        }
    }

    fn shared(seconds: i64, megabytes: u64) -> VideoSettings {
        Budget::new(seconds * SECOND, megabytes * MEGABYTE)
            .unwrap()
            .limit(recording())
    }

    #[test]
    fn stays_below_the_size() {
        for seconds in [1, 10, 60, 300] {
            let Some(budget) = Budget::new(seconds * SECOND, 10 * MEGABYTE) else {
                continue;
            };
            let bits = (budget.video + budget.sound) * seconds as u64;
            assert!(bits < 80 * MEGABYTE);
        }
    }

    #[test]
    fn refuses_what_cannot_be_recognized() {
        assert!(Budget::new(3600 * SECOND, 10 * MEGABYTE).is_none());
        assert!(Budget::new(180 * SECOND, 10 * MEGABYTE).is_some());
    }

    #[test]
    fn longer_clips_get_smaller_pictures() {
        assert_eq!((shared(5, 10).height, shared(5, 10).fps), (1440, 60));
        assert_eq!((shared(15, 10).height, shared(15, 10).fps), (1080, 60));
        assert_eq!((shared(30, 10).height, shared(30, 10).fps), (720, 60));
        assert_eq!((shared(60, 10).height, shared(60, 10).fps), (720, 30));
        assert!(shared(180, 10).height < 540);
        assert_eq!(shared(5, 10).codec, VideoCodec::H264);
    }

    #[test]
    fn wide_pictures_fit_into_the_encoder() {
        let wide = VideoSettings {
            width: 5120,
            ..recording()
        };
        for megabytes in [1, 10, 100, 1000] {
            let limited = Budget::new(10 * SECOND, megabytes * MEGABYTE)
                .unwrap()
                .limit(wide);
            assert!(limited.width <= 3840 && limited.height <= 1080);
        }
        let large = Budget::new(5 * SECOND, 100 * MEGABYTE).unwrap();
        assert_eq!(large.limit(wide).width, 3840);
    }

    #[test]
    fn never_grows() {
        let small = VideoSettings {
            width: 641,
            height: 361,
            fps: 30,
            bitrate: 300_000,
            ..recording()
        };
        let limited = Budget::new(10 * SECOND, 50 * MEGABYTE)
            .unwrap()
            .limit(small);
        assert_eq!((limited.width, limited.height), (640, 360));
        assert_eq!((limited.fps, limited.bitrate), (30, 300_000));
    }
}
