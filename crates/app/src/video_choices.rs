//! What a recording can look like, and how much room that needs.

use shadowcut_config::{Codec, Settings};
use shadowcut_protocol::DisplayInfo;

use crate::choices::{Choices, Entry, with_current};

const HEIGHTS: [u32; 5] = [2160, 1440, 1080, 720, 480];
const FRAME_RATES: [u32; 5] = [30, 60, 120, 144, 240];
const BITRATES: [u32; 10] = [8, 15, 20, 30, 40, 50, 60, 80, 100, 150];

impl Choices<'_> {
    pub fn resolutions(&self) -> Vec<Entry> {
        let native = self.text("video.native", |settings| settings.video.height = None);
        let chosen = self.settings.video.height;
        let tallest = self.display().map_or(u32::MAX, |display| display.height);
        let smaller = with_current(&HEIGHTS, chosen)
            .into_iter()
            .rev()
            .filter(|height| Some(*height) == chosen || *height < tallest)
            .map(|height| {
                self.entry(lines(height), |settings| {
                    settings.video.height = Some(height);
                })
            });
        std::iter::once(native).chain(smaller).collect()
    }

    /// Leaves out what the monitor cannot show anyway.
    pub fn frame_rates(&self) -> Vec<Entry> {
        let fastest = self.fastest();
        let useful: Vec<_> = FRAME_RATES
            .into_iter()
            .filter(|fps| *fps <= fastest)
            .collect();
        let rates = with_current(&useful, Some(self.settings.video.fps));
        let rates = rates
            .into_iter()
            .map(|fps| self.entry(fps.to_string(), |settings| settings.video.fps = fps));
        rates.collect()
    }

    pub fn bitrates(&self) -> Vec<Entry> {
        let entry = |mbps| {
            self.entry(megabits(mbps), |settings| {
                settings.video.bitrate_mbps = mbps
            })
        };
        self.all_bitrates().into_iter().map(entry).collect()
    }

    pub fn codecs(&self) -> Vec<Entry> {
        [("video.h264", Codec::H264), ("video.hevc", Codec::Hevc)]
            .map(|(key, codec)| self.text(key, |settings| settings.video.codec = codec))
            .into()
    }

    /// The lowest bitrate at which fast scenes stay sharp, for the chosen
    /// picture, frame rate and codec. Comes with its place in the list.
    pub fn recommended_bitrate(&self) -> Option<(Option<usize>, String)> {
        let mbps = self.recommended_mbps()?;
        let place = self.all_bitrates().iter().position(|known| *known == mbps);
        Some((place, megabits(mbps)))
    }

    pub fn recommended_mbps(&self) -> Option<u32> {
        const H264_BITS_PER_PIXEL: f64 = 0.13;
        const HEVC_BITS_PER_PIXEL: f64 = 0.09;
        let video = &self.settings.video;
        let display = self.display()?;
        let height = f64::from(self.used_height()?);
        let width = f64::from(display.width) * height / f64::from(display.height.max(1));
        let bits = match video.codec {
            Codec::H264 => H264_BITS_PER_PIXEL,
            Codec::Hevc => HEVC_BITS_PER_PIXEL,
        };
        let needed = width * height * f64::from(video.fps) * bits / 1e6;
        BITRATES
            .into_iter()
            .find(|mbps| f64::from(*mbps) >= needed)
            .or(BITRATES.last().copied())
    }

    fn all_bitrates(&self) -> Vec<u32> {
        with_current(&BITRATES, Some(self.settings.video.bitrate_mbps))
    }

    /// The size of a recording, roughly, because it depends on the picture.
    pub fn estimated_size(&self, seconds: u32) -> u64 {
        const STEP: u64 = 10 << 20;
        let mbps = f64::from(self.settings.video.bitrate_mbps);
        let bytes = mbps * 1e6 / 8.0 * f64::from(seconds);
        (bytes as u64).div_ceil(STEP) * STEP
    }

    /// Such as `1440p · 60 FPS · 40 Mbps`.
    pub fn video_specs(&self) -> String {
        let video = &self.settings.video;
        let rates = [format!("{} FPS", video.fps), megabits(video.bitrate_mbps)];
        let specs: Vec<_> = self
            .used_height()
            .map(lines)
            .into_iter()
            .chain(rates)
            .collect();
        specs.join(" · ")
    }

    /// Recordings are never larger than the monitor.
    pub fn used_height(&self) -> Option<u32> {
        let native = self.display().map(|display| display.height);
        let chosen = self.settings.video.height;
        native.into_iter().chain(chosen).min()
    }

    /// Changes the picture to one of these qualities, as far as the monitor can
    /// show that. Without a height, all of the monitor is recorded.
    pub fn set_picture(&self, settings: &mut Settings, height: Option<u32>, fps: u32) {
        let display = self.display();
        settings.video.height =
            height.filter(|height| display.is_none_or(|display| *height < display.height));
        let fastest = self.fastest().min(fps);
        let usual = FRAME_RATES.into_iter().rev().find(|fps| *fps <= fastest);
        settings.video.fps = usual.unwrap_or(fastest);
    }

    /// Slow monitors still get smooth recordings.
    fn fastest(&self) -> u32 {
        let display = self.display();
        display.map_or(u32::MAX, |display| display.refresh_hz.max(60))
    }

    /// The chosen monitor, or the primary one like the service does.
    fn display(&self) -> Option<&DisplayInfo> {
        self.displays
            .iter()
            .find(|display| Some(&display.name) == self.settings.video.display.as_ref())
            .or(self.displays.first())
    }
}

/// How the height of a picture is usually called, such as `1080p`.
fn lines(height: u32) -> String {
    format!("{height}p")
}

fn megabits(mbps: u32) -> String {
    format!("{mbps} Mbps")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::choices::tests::{labels, with_choices};
    use crate::ui::ChoiceId;

    #[test]
    fn offers_only_what_the_monitor_can_show() {
        let settings = Settings::default();
        let (rates, chosen) = labels(&settings, ChoiceId::Fps);
        assert_eq!(rates, ["30", "60", "120", "144"]);
        assert_eq!(chosen, Some(1));
        let (sizes, chosen) = labels(&settings, ChoiceId::Resolution);
        assert_eq!(sizes, ["Same as monitor", "1080p", "720p", "480p"]);
        assert_eq!(chosen, Some(0));
    }

    #[test]
    fn shows_values_that_were_set_by_hand() {
        let mut settings = Settings::default();
        settings.video.fps = 90;
        settings.video.height = Some(900);
        settings.video.bitrate_mbps = 35;
        for (id, value) in [
            (ChoiceId::Fps, "90"),
            (ChoiceId::Resolution, "900p"),
            (ChoiceId::Bitrate, "35 Mbps"),
        ] {
            let (values, chosen) = labels(&settings, id);
            assert_eq!(values[chosen.unwrap()], value);
        }
    }

    #[test]
    fn recommends_more_for_faster_pictures() {
        let mut settings = Settings::default();
        let recommended = |settings: &Settings| {
            let bitrate = with_choices(settings, (1440, 144), |choices| {
                choices.recommended_bitrate().unwrap()
            });
            let (all, _) = labels(settings, ChoiceId::Bitrate);
            assert_eq!(all[bitrate.0.unwrap()], bitrate.1);
            bitrate.1
        };
        assert_eq!(recommended(&settings), "30 Mbps");
        settings.video.fps = 120;
        assert_eq!(recommended(&settings), "60 Mbps");
        settings.video.codec = Codec::Hevc;
        assert_eq!(recommended(&settings), "40 Mbps");
    }

    #[test]
    fn describes_the_picture_that_is_really_recorded() {
        let mut settings = Settings::default();
        let specs = |settings: &Settings| {
            with_choices(settings, (1080, 60), |choices| choices.video_specs())
        };
        assert_eq!(specs(&settings), "1080p · 60 FPS · 40 Mbps");
        settings.video.height = Some(1440);
        assert_eq!(specs(&settings), "1080p · 60 FPS · 40 Mbps");
        settings.video.height = Some(720);
        assert_eq!(specs(&settings), "720p · 60 FPS · 40 Mbps");
    }
}
