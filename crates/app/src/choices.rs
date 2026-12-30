//! The lists that settings are chosen from.

use shadowcut_config::{MicrophoneDevice, Settings};
use shadowcut_i18n::{Language, Texts};
use shadowcut_protocol::DisplayInfo;

use crate::ui::ChoiceId;

/// How many gigabytes the clips may need before the user is told.
const CLIP_LIMITS: [u32; 6] = [10, 25, 50, 100, 250, 500];
/// The usual ones in seconds. All others can be typed.
const REPLAY_LENGTHS: [u32; 5] = [30, 60, 120, 300, 600];

/// The texts for seconds and for whole minutes. Words around a number change with
/// it in some languages, so each needs its own sentence.
pub const SHORT_LENGTH: [&str; 2] = ["unit.seconds_short", "unit.minutes_short"];

pub fn length_text(seconds: u32, [in_seconds, in_minutes]: [&str; 2], texts: &Texts) -> String {
    if seconds.is_multiple_of(60) {
        texts.with(in_minutes, "count", &(seconds / 60).to_string())
    } else {
        texts.with(in_seconds, "count", &seconds.to_string())
    }
}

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
            ChoiceId::Codec => self.codecs(),
            ChoiceId::Microphone => self.microphone_modes(),
            ChoiceId::MicrophoneDevice => self.microphone_devices(),
            ChoiceId::Language => self.languages(),
            ChoiceId::ClipsLimit => self.clips_limits(),
            ChoiceId::ReplayLength => self.replay_lengths(),
        }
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

    fn replay_lengths(&self) -> Vec<Entry> {
        let lengths = REPLAY_LENGTHS.into_iter().map(|seconds| {
            let label = length_text(seconds, SHORT_LENGTH, self.texts);
            self.entry(label, |settings| settings.replay.seconds = seconds)
        });
        lengths.collect()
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
pub fn with_current(common: &[u32], current: Option<u32>) -> Vec<u32> {
    let mut values: Vec<_> = common.iter().copied().chain(current).collect();
    values.sort_unstable();
    values.dedup();
    values
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Lets a test choose from the lists of a monitor.
    pub fn with_choices<T>(
        settings: &Settings,
        (height, refresh_hz): (u32, u32),
        read: impl FnOnce(&Choices) -> T,
    ) -> T {
        let display = DisplayInfo {
            name: "A".to_owned(),
            width: height * 16 / 9,
            height,
            refresh_hz,
            is_primary: true,
        };
        read(&Choices {
            settings,
            displays: &[display],
            microphones: None,
            texts: &Texts::new(Language::English),
        })
    }

    /// What a list shows, and the place of the current value.
    pub fn labels(settings: &Settings, id: ChoiceId) -> (Vec<String>, Option<usize>) {
        let entries = with_choices(settings, (1440, 144), |choices| choices.entries(id));
        let index = entries.iter().position(|entry| entry.settings == *settings);
        let labels = entries.into_iter().map(|entry| entry.label);
        (labels.collect(), index)
    }

    #[test]
    fn every_list_contains_the_current_value() {
        for id in [
            ChoiceId::Monitor,
            ChoiceId::Resolution,
            ChoiceId::Fps,
            ChoiceId::Bitrate,
            ChoiceId::Codec,
            ChoiceId::Microphone,
            ChoiceId::MicrophoneDevice,
            ChoiceId::Language,
            ChoiceId::ClipsLimit,
            ChoiceId::ReplayLength,
        ] {
            assert!(labels(&Settings::default(), id).1.is_some(), "{id:?}");
        }
    }

    #[test]
    fn a_length_that_was_typed_is_none_of_the_usual_ones() {
        let mut settings = Settings::default();
        let (lengths, chosen) = labels(&settings, ChoiceId::ReplayLength);
        assert_eq!(lengths, ["30 s", "1 min", "2 min", "5 min", "10 min"]);
        assert_eq!(chosen, Some(1));
        settings.replay.seconds = 90;
        let (same, chosen) = labels(&settings, ChoiceId::ReplayLength);
        assert_eq!((same, chosen), (lengths, None));
    }

    #[test]
    fn whole_minutes_are_not_shown_in_seconds() {
        let texts = Texts::new(Language::Turkish);
        assert_eq!(length_text(120, SHORT_LENGTH, &texts), "2 dk");
        assert_eq!(length_text(90, SHORT_LENGTH, &texts), "90 sn");
    }
}
