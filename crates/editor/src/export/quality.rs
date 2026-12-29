use shadowcut_media::{RateControl, VideoCodec, VideoSettings};

/// HEVC needs about this much of the data of H.264 for the same quality.
const HEVC_SHARE: f64 = 0.7;

/// How the picture is encoded, if the user does not leave that to the program.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Quality {
    /// That of the clip if empty.
    pub codec: Option<VideoCodec>,
    /// Bits per second. Keeps the quality of the clip if empty.
    pub bitrate: Option<u64>,
    pub rate: RateControl,
}

impl Quality {
    /// Whether a picture with this codec must be encoded again.
    pub fn change(self, original: Option<VideoCodec>) -> bool {
        self.bitrate.is_some() || self.codec.is_some_and(|codec| Some(codec) != original)
    }

    pub(super) fn apply(self, original: VideoSettings) -> VideoSettings {
        let codec = self.codec.unwrap_or(original.codec);
        let share = match (original.codec, codec) {
            (VideoCodec::H264, VideoCodec::Hevc) => HEVC_SHARE,
            (VideoCodec::Hevc, VideoCodec::H264) => 1.0 / HEVC_SHARE,
            _ => 1.0,
        };
        let same_quality = (original.bitrate as f64 * share) as u64;
        VideoSettings {
            codec,
            bitrate: self.bitrate.unwrap_or(same_quality),
            ..original
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ORIGINAL: VideoSettings = VideoSettings {
        codec: VideoCodec::H264,
        width: 1920,
        height: 1080,
        fps: 60,
        bitrate: 20_000_000,
    };

    fn codec(codec: VideoCodec) -> Quality {
        Quality {
            codec: Some(codec),
            ..Quality::default()
        }
    }

    #[test]
    fn encodes_again_only_for_a_difference() {
        let original = Some(VideoCodec::H264);
        assert!(!Quality::default().change(original));
        assert!(!codec(VideoCodec::H264).change(original));
        assert!(codec(VideoCodec::Hevc).change(original));
        let slow = Quality {
            bitrate: Some(6_000_000),
            ..Quality::default()
        };
        assert!(slow.change(original));
    }

    #[test]
    fn uses_what_was_chosen() {
        let small = Quality {
            bitrate: Some(6_000_000),
            ..codec(VideoCodec::Hevc)
        }
        .apply(ORIGINAL);
        assert_eq!((small.codec, small.bitrate), (VideoCodec::Hevc, 6_000_000));
        assert_eq!((small.width, small.height, small.fps), (1920, 1080, 60));
    }

    #[test]
    fn keeps_the_quality_in_another_codec() {
        assert_eq!(codec(VideoCodec::Hevc).apply(ORIGINAL).bitrate, 14_000_000);
        assert_eq!(Quality::default().apply(ORIGINAL).bitrate, 20_000_000);
    }
}
