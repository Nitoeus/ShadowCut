use shadowcut_config::{Codec, MicrophoneDevice, Settings};
use shadowcut_i18n::{Language, Texts};
use shadowcut_protocol::DisplayInfo;

use crate::ui::ChoiceId;

const HEIGHTS: [u32; 5] = [2160, 1440, 1080, 720, 480];
const FPS: [u32; 5] = [30, 60, 120, 144, 240];
/// How many gigabytes the clips may need before the user is told.
const CLIP_LIMITS: [u32; 6] = [10, 25, 50, 100, 250, 500];
const BITRATES: [u32; 10] = [8, 15, 20, 30, 40, 50, 60, 80, 100, 150];

/// One line of a list, with the settings that choosing it results in.
#[derive(Debug)]
pub struct Entry {
    pub label: String,
    pub settings: Settings,
}

/// Creates the lists of the settings page.
pub struct Choices<'a> {
    pub settings: &'a Settings,
    pub displays: &'a [DisplayInfo],
    /// Empty until they are known.
    pub microphones: Option<&'a [MicrophoneDevice]>,
    pub texts: &'a Texts,
}

impl Choices<'_> {
    pub fn entries(&self, id: ChoiceId) -> Vec<Entry> {
        match id {
            ChoiceId::Monitor => self.monitors(),
            ChoiceId::Resolution => self.resolutions(),
            ChoiceId::Fps => self.frame_rates(),
            ChoiceId::Bitrate => self.bitrates(),
            ChoiceId::Codec => vec![
                self.text("video.h264", |settings| settings.video.codec = Codec::H264),
                self.text("video.hevc", |settings| settings.video.codec = Codec::Hevc),
            ],
            ChoiceId::Microphone => self.microphone_modes(),
            ChoiceId::MicrophoneDevice => self.microphone_devices(),
            ChoiceId::Language => self.languages(),
            ChoiceId::ClipsLimit => self.clips_limits(),
        }
    }

    /// The size of a recording, roughly, because it depends on the picture.
    pub fn estimated_size(&self, seconds: u32) -> String {
        const STEP: u64 = 10 << 20;
        let mbps = f64::from(self.settings.video.used_mbps());
        let bytes = mbps * 1e6 / 8.0 * f64::from(seconds);
        self.texts.size((bytes as u64).div_ceil(STEP) * STEP)
    }

    /// The lowest bitrate at which fast scenes stay sharp, for the chosen
    /// picture, frame rate and codec.
    fn recommended_bitrate(&self) -> Option<u32> {
        const H264_BITS_PER_PIXEL: f64 = 0.13;
        const HEVC_BITS_PER_PIXEL: f64 = 0.09;
        let video = &self.settings.video;
        let display = self.display()?;
        let height = f64::from(video.height.unwrap_or(display.height).min(display.height));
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

    fn bitrates(&self) -> Vec<Entry> {
        let recommended = self.recommended_bitrate();
        self.numbers(
            &BITRATES,
            self.settings.video.bitrate_mbps,
            |mbps| {
                let label = format!("{mbps} Mbps");
                if Some(mbps) == recommended {
                    self.texts.with("video.recommended", "value", &label)
                } else {
                    label
                }
            },
            |settings, mbps| settings.video.bitrate_mbps = mbps,
        )
    }

    /// The size of the picture, its frame rate and its bitrate.
    pub fn video_specs(&self) -> Vec<String> {
        let video = &self.settings.video;
        let size = self.display().map(|display| {
            let height = video.height.unwrap_or(display.height).min(display.height);
            dimensions(display, height)
        });
        let rates = [
            format!("{} FPS", video.fps),
            format!("{} Mbps", video.used_mbps()),
        ];
        size.into_iter().chain(rates).collect()
    }
    /// The chosen monitor, or the primary one like the service does.
    fn display(&self) -> Option<&DisplayInfo> {
        self.displays
            .iter()
            .find(|display| Some(&display.name) == self.settings.video.display.as_ref())
            .or(self.displays.first())
    }

    fn monitors(&self) -> Vec<Entry> {
        let primary = self.text("video.primary", |settings| settings.video.display = None);
        let others = self.displays.iter().enumerate().map(|(index, display)| {
            let label = format!(
                "{}: {}, {} Hz",
                index + 1,
                dimensions(display, display.height),
                display.refresh_hz
            );
            self.entry(label, |settings| {
                settings.video.display = Some(display.name.clone());
            })
        });
        std::iter::once(primary).chain(others).collect()
    }

    fn resolutions(&self) -> Vec<Entry> {
        let native = self.text("video.native", |settings| settings.video.height = None);
        let display = self.display();
        let chosen = self.settings.video.height;
        let smaller = with_current(&HEIGHTS, chosen)
            .into_iter()
            .rev()
            .filter(|height| {
                Some(*height) == chosen || display.is_none_or(|display| *height < display.height)
            })
            .map(|height| {
                let label = match display {
                    Some(display) => dimensions(display, height),
                    None => format!("{height}p"),
                };
                self.entry(label, |settings| settings.video.height = Some(height))
            });
        std::iter::once(native).chain(smaller).collect()
    }

    /// Leaves out what the monitor cannot show anyway.
    fn frame_rates(&self) -> Vec<Entry> {
        let chosen = self.settings.video.fps;
        let fastest = self
            .display()
            .map_or(u32::MAX, |display| display.refresh_hz.max(60));
        let useful: Vec<_> = FPS.into_iter().filter(|fps| *fps <= fastest).collect();
        self.numbers(
            &useful,
            chosen,
            |fps| format!("{fps} FPS"),
            |settings, fps| settings.video.fps = fps,
        )
    }

    fn languages(&self) -> Vec<Entry> {
        let system = self.text("settings.language_system", |settings| {
            settings.language = None;
        });
        let others = Language::ALL.into_iter().map(|language| {
            self.entry(language.name().to_owned(), |settings| {
                settings.language = Some(language.code().to_owned());
            })
        });
        std::iter::once(system).chain(others).collect()
    }

    fn clips_limits(&self) -> Vec<Entry> {
        let none = self.text("settings.clips_limit_none", |settings| {
            settings.clips_limit_gb = None;
        });
        let limits = with_current(&CLIP_LIMITS, self.settings.clips_limit_gb);
        let limits = limits.into_iter().map(|limit| {
            self.entry(format!("{limit} GB"), |settings| {
                settings.clips_limit_gb = Some(limit);
            })
        });
        std::iter::once(none).chain(limits).collect()
    }

    fn numbers(
        &self,
        common: &[u32],
        current: u32,
        label: impl Fn(u32) -> String,
        change: impl Fn(&mut Settings, u32),
    ) -> Vec<Entry> {
        with_current(common, Some(current))
            .into_iter()
            .map(|value| self.entry(label(value), |settings| change(settings, value)))
            .collect()
    }

    pub fn text(&self, key: &str, change: impl FnOnce(&mut Settings)) -> Entry {
        self.entry(self.texts.get(key), change)
    }

    pub fn entry(&self, label: String, change: impl FnOnce(&mut Settings)) -> Entry {
        let mut settings = self.settings.clone();
        change(&mut settings);
        Entry { label, settings }
    }
}

/// Adds a value that was set by hand, so it is shown as well.
fn with_current(common: &[u32], current: Option<u32>) -> Vec<u32> {
    let mut values: Vec<_> = common.iter().copied().chain(current).collect();
    values.sort_unstable();
    values.dedup();
    values
}

fn dimensions(display: &DisplayInfo, height: u32) -> String {
    let width = u64::from(display.width) * u64::from(height) / u64::from(display.height.max(1));
    format!("{} × {height}", width / 2 * 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn display() -> DisplayInfo {
        DisplayInfo {
            name: "A".to_owned(),
            width: 2560,
            height: 1440,
            refresh_hz: 144,
            is_primary: true,
        }
    }

    fn labels(settings: &Settings, id: ChoiceId) -> (Vec<String>, Option<usize>) {
        let choices = Choices {
            settings,
            displays: &[display()],
            microphones: None,
            texts: &Texts::new(Language::English),
        };
        let entries = choices.entries(id);
        let index = entries.iter().position(|entry| entry.settings == *settings);
        (
            entries.into_iter().map(|entry| entry.label).collect(),
            index,
        )
    }

    #[test]
    fn offers_only_what_the_monitor_can_show() {
        let settings = Settings::default();
        let (rates, chosen) = labels(&settings, ChoiceId::Fps);
        assert_eq!(rates, ["30 FPS", "60 FPS", "120 FPS", "144 FPS"]);
        assert_eq!(chosen, Some(1));
        let (sizes, chosen) = labels(&settings, ChoiceId::Resolution);
        assert_eq!(
            sizes,
            ["Same as monitor", "1920 × 1080", "1280 × 720", "852 × 480"]
        );
        assert_eq!(chosen, Some(0));
    }

    #[test]
    fn shows_values_that_were_set_by_hand() {
        let mut settings = Settings::default();
        settings.video.fps = 90;
        settings.video.height = Some(900);
        let (rates, chosen) = labels(&settings, ChoiceId::Fps);
        assert_eq!(rates[chosen.unwrap()], "90 FPS");
        let (sizes, chosen) = labels(&settings, ChoiceId::Resolution);
        assert_eq!(sizes[chosen.unwrap()], "1600 × 900");
    }

    #[test]
    fn recommends_more_for_faster_pictures() {
        let mut settings = Settings::default();
        let recommended = |settings: &Settings| {
            let (rates, _) = labels(settings, ChoiceId::Bitrate);
            let mut marked = rates.into_iter().filter(|rate| rate.contains('('));
            (marked.next().unwrap(), marked.next())
        };
        assert_eq!(
            recommended(&settings),
            ("30 Mbps (recommended)".to_owned(), None)
        );
        settings.video.fps = 120;
        assert_eq!(recommended(&settings).0, "60 Mbps (recommended)");
        settings.video.codec = Codec::Hevc;
        assert_eq!(recommended(&settings).0, "40 Mbps (recommended)");
    }

    #[test]
    fn every_list_contains_the_current_value() {
        for id in [
            ChoiceId::Monitor,
            ChoiceId::Bitrate,
            ChoiceId::Codec,
            ChoiceId::Microphone,
            ChoiceId::MicrophoneDevice,
            ChoiceId::Language,
            ChoiceId::ClipsLimit,
        ] {
            assert!(labels(&Settings::default(), id).1.is_some(), "{id:?}");
        }
    }
}
