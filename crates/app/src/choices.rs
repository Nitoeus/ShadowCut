use shadowcut_config::{Codec, MicrophoneMode, Settings, StorageKind};
use shadowcut_i18n::{Language, Texts};
use shadowcut_protocol::DisplayInfo;

use crate::ui::ChoiceId;

const HEIGHTS: [u32; 5] = [2160, 1440, 1080, 720, 480];
const FPS: [u32; 5] = [30, 60, 120, 144, 240];
const BITRATES: [u32; 10] = [8, 15, 20, 30, 40, 50, 60, 80, 100, 150];
const REPLAY_SECONDS: [u32; 7] = [15, 30, 60, 120, 300, 600, 1200];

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
    pub texts: &'a Texts,
}

impl Choices<'_> {
    pub fn entries(&self, id: ChoiceId) -> Vec<Entry> {
        match id {
            ChoiceId::Monitor => self.monitors(),
            ChoiceId::Resolution => self.resolutions(),
            ChoiceId::Fps => self.frame_rates(),
            ChoiceId::Bitrate => self.numbers(
                &BITRATES,
                self.settings.video.bitrate_mbps,
                |mbps| format!("{mbps} Mbps"),
                |settings, mbps| settings.video.bitrate_mbps = mbps,
            ),
            ChoiceId::Codec => vec![
                self.text("video.h264", |settings| settings.video.codec = Codec::H264),
                self.text("video.hevc", |settings| settings.video.codec = Codec::Hevc),
            ],
            ChoiceId::ReplayLength => self.numbers(
                &REPLAY_SECONDS,
                self.settings.replay.seconds,
                |seconds| self.texts.duration(seconds),
                |settings, seconds| settings.replay.seconds = seconds,
            ),
            ChoiceId::ReplayStorage => self.storages(),
            ChoiceId::Microphone => vec![
                self.microphone("microphone.off", MicrophoneMode::Off),
                self.microphone("microphone.always_on", MicrophoneMode::AlwaysOn),
                self.microphone("microphone.push_to_talk", MicrophoneMode::PushToTalk),
                self.microphone("microphone.toggle", MicrophoneMode::Toggle),
            ],
            ChoiceId::Language => self.languages(),
        }
    }

    /// The size of a recording, roughly, because it depends on the picture.
    pub fn estimated_size(&self, seconds: u32) -> String {
        self.size_at(self.settings.video.bitrate_mbps.into(), seconds)
    }

    /// The memory that the engine reserves for a replay. It holds some seconds
    /// more than the replay, all of them as busy as they can get.
    fn replay_memory(&self) -> String {
        const EXTRA_SECONDS: u32 = 7;
        const BUSY: f64 = 1.5 * 1.1;
        let mbps = f64::from(self.settings.video.bitrate_mbps) * BUSY;
        self.size_at(mbps, self.settings.replay.seconds + EXTRA_SECONDS)
    }

    fn size_at(&self, mbps: f64, seconds: u32) -> String {
        const STEP: u64 = 10 << 20;
        let bytes = mbps * 1e6 / 8.0 * f64::from(seconds);
        self.texts.size((bytes as u64).div_ceil(STEP) * STEP)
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
            format!("{} Mbps", video.bitrate_mbps),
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

    fn storages(&self) -> Vec<Entry> {
        let memory = self
            .texts
            .with("settings.storage_memory", "size", &self.replay_memory());
        vec![
            self.text("settings.storage_disk", |settings| {
                settings.replay.storage = StorageKind::Disk;
            }),
            self.entry(memory, |settings| {
                settings.replay.storage = StorageKind::Memory;
            }),
        ]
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

    fn microphone(&self, key: &str, mode: MicrophoneMode) -> Entry {
        self.text(key, |settings| settings.audio.microphone = mode)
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

    fn text(&self, key: &str, change: impl FnOnce(&mut Settings)) -> Entry {
        self.entry(self.texts.get(key), change)
    }

    fn entry(&self, label: String, change: impl FnOnce(&mut Settings)) -> Entry {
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
    fn every_list_contains_the_current_value() {
        for id in [
            ChoiceId::Monitor,
            ChoiceId::Bitrate,
            ChoiceId::Codec,
            ChoiceId::ReplayLength,
            ChoiceId::ReplayStorage,
            ChoiceId::Microphone,
            ChoiceId::Language,
        ] {
            assert!(labels(&Settings::default(), id).1.is_some(), "{id:?}");
        }
    }
}
