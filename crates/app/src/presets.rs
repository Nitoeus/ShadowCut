//! Qualities that are chosen with one click.

use shadowcut_config::{Codec, Settings};

use crate::choices::Choices;
use crate::ui::QualityPreset;

/// Size, smoothness and sharpness that fit together. A monitor that cannot show
/// that much gets what it can.
struct Preset {
    name: &'static str,
    /// What it is good for.
    hint: &'static str,
    /// None is the size of the monitor.
    height: Option<u32>,
    fps: u32,
    codec: Codec,
    /// Large and fast pictures get more.
    mbps: u32,
}

const PRESETS: [Preset; 4] = [
    Preset {
        name: "video.preset_small",
        hint: "video.preset_small_hint",
        height: Some(1080),
        fps: 60,
        codec: Codec::Hevc,
        mbps: 15,
    },
    Preset {
        name: "video.preset_balanced",
        hint: "video.preset_balanced_hint",
        height: Some(1080),
        fps: 60,
        codec: Codec::H264,
        mbps: 20,
    },
    Preset {
        name: "video.preset_high",
        hint: "video.preset_high_hint",
        height: Some(1440),
        fps: 120,
        codec: Codec::H264,
        mbps: 40,
    },
    // More pictures per second would take power away from the game.
    Preset {
        name: "video.preset_best",
        hint: "video.preset_best_hint",
        height: None,
        fps: 144,
        codec: Codec::H264,
        mbps: 80,
    },
];

impl Choices<'_> {
    /// The cards of the settings page.
    pub fn presets(&self) -> Vec<QualityPreset> {
        let cards = PRESETS.iter().map(|preset| {
            let settings = self.with_quality(preset);
            let choices = self.with(&settings);
            QualityPreset {
                name: self.texts.get(preset.name).into(),
                hint: self.texts.get(preset.hint).into(),
                specs: choices.video_specs().into(),
                size: self.texts.size(choices.estimated_size(60)).into(),
            }
        });
        cards.collect()
    }

    /// The place of the preset that is used. The user may have set the same by
    /// hand, or something else.
    pub fn used_preset(&self) -> Option<usize> {
        let look = |settings: &Settings| {
            let video = &settings.video;
            let height = self.with(settings).used_height();
            (height, video.fps, video.codec, video.bitrate_mbps)
        };
        let used = look(self.settings);
        PRESETS
            .iter()
            .position(|preset| look(&self.with_quality(preset)) == used)
    }

    /// The settings after choosing the preset at this place.
    pub fn with_preset(&self, index: usize) -> Option<Settings> {
        Some(self.with_quality(PRESETS.get(index)?))
    }

    fn with_quality(&self, preset: &Preset) -> Settings {
        let mut settings = self.settings.clone();
        self.set_picture(&mut settings, preset.height, preset.fps);
        settings.video.codec = preset.codec;
        let recommended = self.with(&settings).recommended_mbps();
        settings.video.bitrate_mbps = preset.mbps.max(recommended.unwrap_or_default());
        settings
    }

    /// The same lists for other settings.
    fn with<'a>(&'a self, settings: &'a Settings) -> Choices<'a> {
        Choices {
            settings,
            displays: self.displays,
            microphones: self.microphones,
            texts: self.texts,
        }
    }
}

#[cfg(test)]
mod tests {
    use shadowcut_i18n::{Language, Texts};

    use super::*;
    use crate::choices::tests::with_choices;

    fn specs(monitor: (u32, u32)) -> Vec<String> {
        with_choices(&Settings::default(), monitor, |choices| {
            let presets = choices.presets().into_iter();
            presets.map(|preset| preset.specs.to_string()).collect()
        })
    }

    #[test]
    fn presets_follow_the_monitor() {
        assert_eq!(
            specs((1440, 165)),
            [
                "1080p · 60 FPS · 15 Mbps",
                "1080p · 60 FPS · 20 Mbps",
                "1440p · 120 FPS · 60 Mbps",
                "1440p · 144 FPS · 80 Mbps",
            ]
        );
        assert_eq!(
            specs((2160, 60))[2..],
            ["1440p · 60 FPS · 40 Mbps", "2160p · 60 FPS · 80 Mbps"]
        );
        assert_eq!(
            specs((768, 75))[1..3],
            ["768p · 60 FPS · 20 Mbps", "768p · 60 FPS · 40 Mbps"]
        );
    }

    #[test]
    fn an_unknown_monitor_gets_no_invented_size() {
        let choices = Choices {
            settings: &Settings::default(),
            displays: &[],
            microphones: None,
            texts: &Texts::new(Language::English),
        };
        assert_eq!(choices.presets()[3].specs, "144 FPS \u{b7} 80 Mbps");
    }

    #[test]
    fn a_chosen_preset_is_marked() {
        for monitor in [(1080, 60), (1440, 144), (2160, 240)] {
            for index in 0..PRESETS.len() {
                let settings = with_choices(&Settings::default(), monitor, |choices| {
                    choices.with_preset(index).unwrap()
                });
                let used = with_choices(&settings, monitor, |choices| choices.used_preset());
                assert_eq!(used, Some(index), "{monitor:?}");
            }
        }
    }

    #[test]
    fn values_of_the_user_belong_to_no_preset() {
        let mut settings = Settings::default();
        let used = |settings: &Settings| {
            with_choices(settings, (1080, 60), |choices| choices.used_preset())
        };
        // What new users have.
        assert_eq!(used(&settings), Some(2));
        settings.video.height = Some(1080);
        assert_eq!(used(&settings), Some(2));
        settings.video.bitrate_mbps = 50;
        assert_eq!(used(&settings), None);
    }
}
