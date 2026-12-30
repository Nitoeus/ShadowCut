use shadowcut_media::{VideoCodec, VideoSettings};

use super::budget::even;

/// Smaller pictures need a little more data for every pixel, and fewer ones a
/// little more for each.
const DETAIL: f64 = 0.75;

/// What the picture may have at most. Smaller originals stay as they are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Limits {
    pub height: Option<u32>,
    pub fps: Option<u32>,
}

impl Limits {
    /// Those of an encoder, in the shape of a picture with this size.
    pub(super) fn of_encoder(codec: VideoCodec, (width, height): (u32, u32)) -> Self {
        let (longest, most) = (width.max(height), codec.largest_side());
        let largest = u64::from(height) * u64::from(most) / u64::from(longest.max(1));
        Self {
            height: (longest > most).then_some(largest as u32),
            fps: None,
        }
    }

    /// Whether a picture of this size and speed must be encoded again.
    pub fn change(self, height: u32, fps: u32) -> bool {
        self.height.is_some_and(|most| height > most) || self.fps.is_some_and(|most| fps > most)
    }

    pub(super) fn apply(self, original: VideoSettings) -> VideoSettings {
        if !self.change(original.height, original.fps) {
            return original;
        }
        let height = self
            .height
            .map_or(original.height, |most| most.min(original.height));
        let fps = self.fps.map_or(original.fps, |most| most.min(original.fps));
        let width = original.width * height / original.height.max(1);
        let part = |new: u32, old: u32| f64::from(new) / f64::from(old.max(1));
        let amount = part(height, original.height).powi(2) * part(fps, original.fps);
        VideoSettings {
            width: even(width),
            height: even(height),
            fps,
            bitrate: (original.bitrate as f64 * amount.powf(DETAIL)) as u64,
            ..original
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ORIGINAL: VideoSettings = VideoSettings {
        codec: VideoCodec::Hevc,
        width: 2560,
        height: 1440,
        fps: 60,
        bitrate: 40_000_000,
    };

    fn limited(height: Option<u32>, fps: Option<u32>) -> VideoSettings {
        Limits { height, fps }.apply(ORIGINAL)
    }

    #[test]
    fn makes_the_picture_smaller_in_its_shape() {
        let small = limited(Some(720), Some(30));
        assert_eq!((small.width, small.height, small.fps), (1280, 720, 30));
        assert!((5_000_000..12_000_000).contains(&small.bitrate));
        assert_eq!(small.codec, VideoCodec::Hevc);
    }

    #[test]
    fn never_grows() {
        let same = limited(Some(2160), Some(60));
        assert_eq!((same.width, same.height, same.fps), (2560, 1440, 60));
        assert_eq!(same.bitrate, ORIGINAL.bitrate);
        assert!(!Limits::default().change(1440, 60));
        assert!(!limits(1440, 60).change(1440, 60));
        assert!(limits(1080, 60).change(1440, 60));
        assert!(limits(1440, 30).change(1440, 60));
    }

    fn limits(height: u32, fps: u32) -> Limits {
        Limits {
            height: Some(height),
            fps: Some(fps),
        }
    }

    #[test]
    fn fits_large_pictures_into_the_encoder() {
        let fitted = |codec, width, height| {
            let original = VideoSettings {
                width,
                height,
                ..ORIGINAL
            };
            let fitted = Limits::of_encoder(codec, (width, height)).apply(original);
            (fitted.width, fitted.height)
        };
        assert_eq!(fitted(VideoCodec::H264, 5120, 1440), (4096, 1152));
        assert_eq!(fitted(VideoCodec::H264, 2160, 5120), (1728, 4096));
        assert_eq!(fitted(VideoCodec::H264, 5160, 2160), (4094, 1714));
        assert_eq!(fitted(VideoCodec::H264, 4096, 2160), (4096, 2160));
        assert_eq!(fitted(VideoCodec::Hevc, 7680, 4320), (7680, 4320));
        assert_eq!(fitted(VideoCodec::Hevc, 10_240, 1440), (8192, 1152));
    }
}
