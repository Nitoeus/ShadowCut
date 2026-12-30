use std::ffi::CStr;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoCodec {
    H264,
    Hevc,
}

impl VideoCodec {
    pub(crate) fn encoder_name(self) -> &'static CStr {
        match self {
            Self::H264 => c"h264_nvenc",
            Self::Hevc => c"hevc_nvenc",
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::H264 => "NVENC H.264",
            Self::Hevc => "NVENC HEVC",
        }
    }

    /// The most pixels in a row or column that the encoder takes.
    pub fn largest_side(self) -> u32 {
        match self {
            Self::H264 => 4096,
            Self::Hevc => 8192,
        }
    }
}

/// How evenly the encoder spreads its data.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RateControl {
    /// Busy scenes get more and quiet ones less.
    #[default]
    Variable,
    /// Every second gets about the same.
    Constant,
}

impl RateControl {
    pub(crate) fn option(self) -> &'static CStr {
        match self {
            Self::Variable => c"vbr",
            Self::Constant => c"cbr",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct VideoSettings {
    pub codec: VideoCodec,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bitrate: u64,
}

impl VideoSettings {
    /// What busy scenes may use, in bits per second, so they stay sharp.
    pub fn peak_bitrate(&self) -> u64 {
        self.bitrate * 3 / 2
    }

    /// The fastest preset leaves headroom above 120 FPS, even when another
    /// recorder shares the encoder. Otherwise a middle preset gives better quality
    /// at no cost to the game.
    pub(crate) fn preset(&self) -> &'static CStr {
        const FAST_PIXEL_RATE: u64 = 2560 * 1440 * 120;
        let pixel_rate = u64::from(self.width) * u64::from(self.height) * u64::from(self.fps);
        if pixel_rate > FAST_PIXEL_RATE {
            c"p1"
        } else {
            c"p4"
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AudioCodec {
    Aac,
    Mp3,
}

#[derive(Clone, Copy, Debug)]
pub struct AudioFormat {
    pub sample_rate: u32,
    pub channels: u16,
    pub bitrate: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn preset(width: u32, height: u32, fps: u32) -> &'static CStr {
        VideoSettings {
            codec: VideoCodec::H264,
            width,
            height,
            fps,
            bitrate: 40_000_000,
        }
        .preset()
    }

    #[test]
    fn picks_the_fast_preset_only_for_heavy_recordings() {
        assert_eq!(preset(2560, 1440, 120), c"p4");
        assert_eq!(preset(2560, 1440, 144), c"p1");
        assert_eq!(preset(2560, 1440, 240), c"p1");
        assert_eq!(preset(3840, 2160, 120), c"p1");
    }
}
