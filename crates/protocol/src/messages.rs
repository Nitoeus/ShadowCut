use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use shadowcut_config::{Hotkey, MicrophoneDevice, Settings};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Request {
    Status,
    Settings,
    Apply(Box<Settings>),
    StartRecording,
    StopRecording,
    SaveReplay,
    /// Marks this moment of the running recording.
    Mark,
    Displays,
    /// The microphones that are connected now.
    Microphones,
    /// Names of the programs that currently have a sound output.
    Apps,
    /// Waits for the user to press a key.
    RecordHotkey,
    Quit,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Response {
    Done,
    /// Describes the reason in English, for display next to a translated text.
    Failed(String),
    Status(Status),
    Settings(Box<Settings>),
    Displays(Vec<DisplayInfo>),
    Microphones(Vec<MicrophoneDevice>),
    Apps(Vec<String>),
    /// Empty if the user cancelled.
    Hotkey(Option<Hotkey>),
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    /// Length of the running recording.
    pub recording_seconds: Option<u64>,
    /// Its file, and how large that is by now.
    #[serde(default)]
    pub recording_file: Option<PathBuf>,
    #[serde(default)]
    pub recording_bytes: u64,
    /// How many moments of it were marked.
    #[serde(default)]
    pub marks: usize,
    pub replay_running: bool,
    pub microphone_open: bool,
    /// The newest message for the user.
    pub notice: Option<Notice>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Notice {
    /// Grows with every notice, so each one is shown once.
    pub id: u64,
    pub kind: NoticeKind,
    /// Technical reason of a problem in English, or the time that was marked.
    pub detail: Option<String>,
    pub file: Option<PathBuf>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoticeKind {
    RecordingStarted,
    RecordingSaved,
    ReplaySaved,
    ReplayOff,
    CaptureFailed,
    SaveFailed,
    SoundMissing,
    MomentMarked,
    MarkFailed,
    DiskLow,
    ClipsLimit,
}

impl NoticeKind {
    /// Key of the translated text.
    pub fn text_key(self) -> &'static str {
        match self {
            Self::RecordingStarted => "notice.recording_started",
            Self::RecordingSaved => "notice.recording_saved",
            Self::ReplaySaved => "notice.replay_saved",
            Self::ReplayOff => "notice.replay_off",
            Self::CaptureFailed => "notice.capture_failed",
            Self::SaveFailed => "notice.save_failed",
            Self::SoundMissing => "notice.sound_missing",
            Self::MomentMarked => "notice.moment_marked",
            Self::MarkFailed => "notice.mark_failed",
            Self::DiskLow => "notice.disk_low",
            Self::ClipsLimit => "notice.clips_limit",
        }
    }

    pub fn is_problem(self) -> bool {
        matches!(
            self,
            Self::ReplayOff
                | Self::CaptureFailed
                | Self::SaveFailed
                | Self::SoundMissing
                | Self::MarkFailed
                | Self::DiskLow
                | Self::ClipsLimit
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisplayInfo {
    /// Identifies the monitor in the settings.
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub refresh_hz: u32,
    pub is_primary: bool,
}
