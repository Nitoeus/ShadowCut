use std::ops::RangeInclusive;
use std::path::PathBuf;

use serde::{Deserialize, Deserializer, Serialize};
use shadowcut_platform::{app_name, videos_folder};

use crate::tracks::TrackId;

const FPS_RANGE: RangeInclusive<u32> = 24..=240;
const HEIGHT_RANGE: RangeInclusive<u32> = 360..=4320;
const BITRATE_RANGE: RangeInclusive<u32> = 2..=200;
/// Enough for fast scenes with HEVC.
const SMALL_MBPS: u32 = 15;
const REPLAY_RANGE: RangeInclusive<u32> = 15..=1200;

/// Virtual key codes, as defined by Windows.
const RIGHT_CTRL: u16 = 0xA3;
const F5: u16 = 0x74;
const F6: u16 = 0x75;
const F7: u16 = 0x76;
const F8: u16 = 0x77;
const F11: u16 = 0x7A;

/// Everything the user can change. Missing entries get their default.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Follows the language of Windows if empty.
    pub language: Option<String>,
    pub start_with_windows: bool,
    /// Tells above games that something was recorded.
    pub show_notices: bool,
    pub output_folder: PathBuf,
    /// Tells the user when the clips need more than this many gigabytes.
    pub clips_limit_gb: Option<u32>,
    pub video: VideoConfig,
    pub replay: ReplayConfig,
    pub audio: AudioConfig,
    pub hotkeys: HotkeyConfig,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct VideoConfig {
    /// Windows' name of the monitor. Records the primary one if empty.
    pub display: Option<String>,
    pub codec: Codec,
    /// Keeps the monitor's own resolution if empty.
    pub height: Option<u32>,
    pub fps: u32,
    pub bitrate_mbps: u32,
    /// Records with HEVC and few bits, whatever is chosen above.
    pub small_files: bool,
    pub show_cursor: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Codec {
    H264,
    Hevc,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReplayConfig {
    pub enabled: bool,
    pub seconds: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioConfig {
    /// Programs that get a track of their own, besides the game.
    pub apps: Vec<String>,
    /// Records everything else together on one more track.
    pub others: bool,
    pub microphone: MicrophoneMode,
    /// Records the default one of Windows if empty or not connected.
    pub microphone_device: Option<MicrophoneDevice>,
    /// The order the user chose. See [`AudioConfig::tracks`].
    pub order: Vec<TrackId>,
}

/// A microphone, with its name for when it is not connected.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MicrophoneDevice {
    /// Identifies it for Windows.
    pub id: String,
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MicrophoneMode {
    Off,
    AlwaysOn,
    PushToTalk,
    /// One press turns the microphone on, the next one off.
    Toggle,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HotkeyConfig {
    pub record: Option<Hotkey>,
    pub save_replay: Option<Hotkey>,
    /// Each of them opens the microphone. Older versions wrote a single one.
    #[serde(deserialize_with = "one_or_many")]
    pub microphone: Vec<Hotkey>,
    /// Marks a moment of the running recording.
    pub mark: Option<Hotkey>,
}

impl HotkeyConfig {
    /// Settings of older versions have no key for marks, and its default may
    /// already do something else.
    fn free_mark(&mut self) {
        let is_used = |key: &Option<Hotkey>| {
            [self.record, self.save_replay].contains(key)
                || key.is_some_and(|key| self.microphone.contains(&key))
        };
        if self.mark.is_some() && is_used(&self.mark) {
            self.mark = [F6, F5, F11]
                .map(|key| Some(with_alt(key)))
                .into_iter()
                .find(|key| !is_used(key))
                .flatten();
        }
    }
}

/// A key or mouse button with the modifiers that must be held.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hotkey {
    /// Windows' virtual key code.
    pub key: u16,
    #[serde(default)]
    pub ctrl: bool,
    #[serde(default)]
    pub alt: bool,
    #[serde(default)]
    pub shift: bool,
}

fn one_or_many<'de, D: Deserializer<'de>>(source: D) -> Result<Vec<Hotkey>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Keys {
        Many(Vec<Hotkey>),
        One(Hotkey),
    }
    Ok(match Option::<Keys>::deserialize(source)? {
        Some(Keys::Many(keys)) => keys,
        Some(Keys::One(key)) => vec![key],
        None => Vec::new(),
    })
}

fn with_alt(key: u16) -> Hotkey {
    Hotkey {
        key,
        alt: true,
        ..Hotkey::default()
    }
}

impl Settings {
    /// Moves values that were edited by hand back into their allowed range.
    pub fn sanitized(mut self) -> Self {
        let clamp = |value: &mut u32, range: RangeInclusive<u32>| {
            *value = (*value).clamp(*range.start(), *range.end());
        };
        clamp(&mut self.video.fps, FPS_RANGE);
        clamp(&mut self.video.bitrate_mbps, BITRATE_RANGE);
        clamp(&mut self.replay.seconds, REPLAY_RANGE);
        if let Some(height) = &mut self.video.height {
            clamp(height, HEIGHT_RANGE);
        }
        if self.output_folder.as_os_str().is_empty() {
            self.output_folder = Self::default().output_folder;
        }
        let mut known = Vec::new();
        self.audio.apps.retain(|app| {
            let name = app.trim().to_lowercase();
            let is_new = !name.is_empty() && !known.contains(&name);
            known.push(name);
            is_new
        });
        self.hotkeys.free_mark();
        self
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: None,
            start_with_windows: false,
            show_notices: true,
            output_folder: videos_folder().join(app_name()),
            clips_limit_gb: None,
            video: VideoConfig::default(),
            replay: ReplayConfig::default(),
            audio: AudioConfig::default(),
            hotkeys: HotkeyConfig::default(),
        }
    }
}

impl Default for VideoConfig {
    fn default() -> Self {
        Self {
            display: None,
            codec: Codec::H264,
            height: None,
            fps: 60,
            bitrate_mbps: 40,
            small_files: false,
            show_cursor: true,
        }
    }
}

impl VideoConfig {
    /// The codec that recordings really get.
    pub fn used_codec(&self) -> Codec {
        if self.small_files {
            Codec::Hevc
        } else {
            self.codec
        }
    }

    /// The same for the bitrate.
    pub fn used_mbps(&self) -> u32 {
        if self.small_files {
            self.bitrate_mbps.min(SMALL_MBPS)
        } else {
            self.bitrate_mbps
        }
    }
}

impl Default for ReplayConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            seconds: 60,
        }
    }
}

impl Default for AudioConfig {
    fn default() -> Self {
        Self {
            apps: vec!["Discord".to_owned()],
            others: true,
            microphone: MicrophoneMode::PushToTalk,
            microphone_device: None,
            order: Vec::new(),
        }
    }
}

impl Default for HotkeyConfig {
    /// Avoids Alt+F9 and Alt+F10, which NVIDIA ShadowPlay uses.
    fn default() -> Self {
        Self {
            record: Some(with_alt(F7)),
            save_replay: Some(with_alt(F8)),
            microphone: vec![Hotkey {
                key: RIGHT_CTRL,
                ..Hotkey::default()
            }],
            mark: Some(with_alt(F6)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_missing_entries_with_defaults() {
        let settings: Settings = serde_json::from_str(r#"{"video": {"fps": 144}}"#).unwrap();
        assert_eq!(settings.video.fps, 144);
        assert_eq!(settings.video.bitrate_mbps, 40);
        assert_eq!(settings.audio, AudioConfig::default());
    }

    #[test]
    fn small_files_keep_the_choice_of_the_user() {
        let mut video = VideoConfig::default();
        assert_eq!((video.used_codec(), video.used_mbps()), (Codec::H264, 40));
        video.small_files = true;
        assert_eq!((video.used_codec(), video.used_mbps()), (Codec::Hevc, 15));
        video.bitrate_mbps = 8;
        assert_eq!(video.used_mbps(), 8);
    }

    #[test]
    fn older_settings_with_a_storage_still_load() {
        let old = r#"{"replay": {"enabled": true, "seconds": 95, "storage": "memory"}}"#;
        let settings: Settings = serde_json::from_str(old).unwrap();
        assert!(settings.replay.enabled);
        assert_eq!(settings.sanitized().replay.seconds, 95);
    }

    #[test]
    fn the_new_key_never_takes_one_that_is_used() {
        let load = |text: &str| {
            let settings: Settings = serde_json::from_str(text).unwrap();
            settings.sanitized().hotkeys
        };
        let old = r#"{"hotkeys": {"record": {"key": 117, "alt": true}}}"#;
        let hotkeys = load(old);
        assert_eq!(hotkeys.record, Some(with_alt(F6)));
        assert_eq!(hotkeys.mark, Some(with_alt(F5)));
        assert_eq!(load("{}").mark, Some(with_alt(F6)));
        // Removed by the user.
        assert_eq!(load(r#"{"hotkeys": {"mark": null}}"#).mark, None);
    }

    #[test]
    fn a_single_key_for_talking_still_loads() {
        let load = |keys: &str| {
            let text = format!(r#"{{"hotkeys": {{"microphone": {keys}}}}}"#);
            let settings: Settings = serde_json::from_str(&text).unwrap();
            let keys = settings.hotkeys.microphone.into_iter();
            keys.map(|hotkey| hotkey.key).collect::<Vec<_>>()
        };
        assert_eq!(load(r#"{"key": 163, "ctrl": false}"#), [163]);
        assert_eq!(load(r#"[{"key": 163}, {"key": 5}]"#), [163, 5]);
        assert!(load("null").is_empty());
        assert_eq!(Settings::default().hotkeys.microphone[0].key, RIGHT_CTRL);
    }

    #[test]
    fn survives_a_round_trip() {
        let mut settings = Settings::default();
        settings.hotkeys.microphone.push(with_alt(F5));
        settings.audio.microphone_device = Some(MicrophoneDevice {
            id: "{0.0.1.00000000}.{a}".to_owned(),
            name: "Headset".to_owned(),
        });
        let text = serde_json::to_string(&settings).unwrap();
        assert_eq!(serde_json::from_str::<Settings>(&text).unwrap(), settings);
    }

    #[test]
    fn corrects_values_out_of_range() {
        let mut settings = Settings::default();
        settings.video.fps = 1000;
        settings.video.height = Some(1);
        settings.replay.seconds = 0;
        settings.output_folder = PathBuf::new();
        settings.audio.apps = ["Discord", " discord ", "", "Spotify"]
            .map(str::to_owned)
            .into();
        let settings = settings.sanitized();
        assert_eq!(settings.video.fps, 240);
        assert_eq!(settings.video.height, Some(360));
        assert_eq!(settings.replay.seconds, 15);
        assert!(settings.output_folder.ends_with(app_name()));
        assert_eq!(settings.audio.apps, ["Discord", "Spotify"]);
    }
}
