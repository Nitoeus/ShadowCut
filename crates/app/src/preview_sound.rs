//! How loud clips are played in this program. Never changes a file.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::Result;
use serde::{Deserialize, Serialize};
use shadowcut_config::replace_file;
use shadowcut_platform::app_data_folder;
use slint::{ComponentHandle, Timer, TimerMode};

use crate::app::{App, with_app};
use crate::ui::PreviewSound;
use crate::{editor, viewer};

/// A slider arrives in many small steps, but only the last one is stored.
const PAUSE: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Loudness {
    /// The place of the slider, from 0 to 1.
    volume: f32,
    muted: bool,
}

impl Default for Loudness {
    fn default() -> Self {
        Self {
            volume: 1.0,
            muted: false,
        }
    }
}

impl Loudness {
    /// What the samples are multiplied with. Ears notice the steps of a square
    /// more evenly.
    fn gain(self) -> f32 {
        if self.muted {
            0.0
        } else {
            self.volume.clamp(0.0, 1.0).powi(2)
        }
    }
}

#[derive(Default)]
pub struct PreviewSoundStore {
    pause: Timer,
}

pub fn connect(app: &App) {
    let state = app.ui.global::<PreviewSound>();
    let stored = read(&file());
    state.set_volume(stored.volume.clamp(0.0, 1.0));
    state.set_muted(stored.muted);
    state.on_changed(|| with_app(changed));
}

/// What players multiply their sound with.
pub fn gain(app: &App) -> f32 {
    shown(app).gain()
}

fn shown(app: &App) -> Loudness {
    let state = app.ui.global::<PreviewSound>();
    Loudness {
        volume: state.get_volume(),
        muted: state.get_muted(),
    }
}

fn changed(app: &App) {
    let gain = gain(app);
    editor::set_gain(app, gain);
    viewer::set_gain(app, gain);
    app.preview_sound
        .pause
        .start(TimerMode::SingleShot, PAUSE, || {
            with_app(|app| {
                // If this fails, only the next start is louder or quieter.
                let _ = write(&file(), shown(app));
            });
        });
}

fn file() -> PathBuf {
    app_data_folder().join("preview-sound.json")
}

fn read(file: &Path) -> Loudness {
    std::fs::read_to_string(file)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn write(file: &Path, loudness: Loudness) -> Result<()> {
    Ok(replace_file(file, &serde_json::to_string(&loudness)?)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_how_loud_it_was() {
        let folder = std::env::temp_dir().join(format!("shadowcut-sound-{}", std::process::id()));
        let file = folder.join("preview-sound.json");
        assert_eq!(read(&file), Loudness::default());
        let quiet = Loudness {
            volume: 0.5,
            muted: true,
        };
        write(&file, quiet).unwrap();
        assert_eq!(read(&file), quiet);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn mute_wins_over_the_slider() {
        let half = Loudness {
            volume: 0.5,
            muted: false,
        };
        assert_eq!(half.gain(), 0.25);
        assert_eq!(Loudness::default().gain(), 1.0);
        let muted = Loudness {
            muted: true,
            ..half
        };
        assert_eq!(muted.gain(), 0.0);
    }
}
