//! User settings and where they are stored.

mod app_colors;
mod folders;
mod settings;
mod store;
mod tracks;

pub use app_colors::{AppColorStore, AppColors};
pub use folders::{
    CUT, OLD_CLIPS_FOLDER, OLD_RECORDINGS_FOLDER, OLD_REPLAYS_FOLDER, PICTURE, RECORDING, REPLAY,
    SOUND,
};
pub use settings::{
    AudioConfig, Codec, Hotkey, HotkeyConfig, MicrophoneDevice, MicrophoneMode, ReplayConfig,
    Settings, VideoConfig,
};
pub use store::{ConfigError, SettingsStore, replace_file};
pub use tracks::TrackId;
