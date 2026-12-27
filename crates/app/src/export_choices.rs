//! How the editor writes new clips. Remembered for the next one.

use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::{Deserialize, Serialize};
use shadowcut_config::replace_file;
use shadowcut_editor::{Limits, SoundFormat};
use shadowcut_platform::app_data_folder;
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::app::{App, with_app};
use crate::clips_page;
use crate::ui::{ExportState, ViewerState};

/// The choices in the order of the window. The first one changes nothing.
pub const HEIGHTS: [Option<u32>; 4] = [None, Some(1440), Some(1080), Some(720)];
pub const RATES: [Option<u32>; 4] = [None, Some(120), Some(60), Some(30)];
const SOUND_FORMATS: [SoundFormat; 3] = [SoundFormat::Mp3, SoundFormat::M4a, SoundFormat::Wav];

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Choices {
    only_copy: bool,
    separate_sounds: bool,
    /// Places in the lists of the window.
    size: i32,
    height: i32,
    /// Named anew when 120 FPS moved the places of the others.
    #[serde(rename = "rate")]
    fps: i32,
    /// Of files with nothing but sound.
    sound_format: i32,
    separate_files: bool,
    /// Those of the viewer, which cuts without the editor.
    viewer_only_copy: bool,
    #[serde(rename = "viewer_rate")]
    viewer_fps: i32,
}

impl Default for Choices {
    fn default() -> Self {
        Self {
            only_copy: true,
            separate_sounds: false,
            size: 0,
            height: 0,
            fps: 0,
            sound_format: 0,
            separate_files: false,
            viewer_only_copy: false,
            viewer_fps: 0,
        }
    }
}

pub fn connect(app: &App) {
    let state = app.ui.global::<ExportState>();
    let choices = read(&file());
    state.set_only_copy(choices.only_copy);
    state.set_separate_sounds(choices.separate_sounds);
    state.set_separate_files(choices.separate_files);
    state.set_size_choice(choices.size.clamp(0, 3));
    state.set_height_choice(choices.height.clamp(0, HEIGHTS.len() as i32 - 1));
    state.set_fps_choice(choices.fps.clamp(0, RATES.len() as i32 - 1));
    let formats = SOUND_FORMATS.len() as i32;
    state.set_sound_format(choices.sound_format.clamp(0, formats - 1));
    state.on_changed(|| with_app(changed));

    let viewer = app.ui.global::<ViewerState>();
    viewer.set_only_copy(choices.viewer_only_copy);
    viewer.set_fps_choice(choices.viewer_fps.clamp(0, RATES.len() as i32 - 1));
    viewer.on_choices_changed(|| with_app(changed));
}

fn changed(app: &App) {
    let state = app.ui.global::<ExportState>();
    let viewer = app.ui.global::<ViewerState>();
    let choices = Choices {
        only_copy: state.get_only_copy(),
        separate_sounds: state.get_separate_sounds(),
        size: state.get_size_choice(),
        height: state.get_height_choice(),
        fps: state.get_fps_choice(),
        sound_format: state.get_sound_format(),
        separate_files: state.get_separate_files(),
        viewer_only_copy: viewer.get_only_copy(),
        viewer_fps: viewer.get_fps_choice(),
    };
    if let Err(error) = write(&file(), choices) {
        clips_page::report(&error);
    }
}

/// What the picture may have at most.
pub fn limits(state: &ExportState<'_>) -> Limits {
    Limits {
        height: chosen(&HEIGHTS, state.get_height_choice()),
        fps: rate(state.get_fps_choice()),
    }
}

/// What a file with nothing but sound is.
pub fn sound_format(state: &ExportState<'_>) -> SoundFormat {
    let format = SOUND_FORMATS.get(state.get_sound_format() as usize);
    format.copied().unwrap_or(SOUND_FORMATS[0])
}

/// The most pictures per second.
pub fn rate(choice: i32) -> Option<u32> {
    chosen(&RATES, choice)
}

fn chosen(list: &[Option<u32>], choice: i32) -> Option<u32> {
    list.get(choice as usize).copied().flatten()
}

/// Which choices change nothing, because the clip has no more.
pub fn useless(list: &[Option<u32>], original: u32) -> ModelRc<bool> {
    let useless = list
        .iter()
        .map(|most| most.is_some_and(|most| most >= original));
    ModelRc::new(useless.collect::<VecModel<_>>())
}

fn file() -> PathBuf {
    app_data_folder().join("export.json")
}

fn read(file: &Path) -> Choices {
    std::fs::read_to_string(file)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn write(file: &Path, choices: Choices) -> Result<()> {
    Ok(replace_file(file, &serde_json::to_string(&choices)?)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_without_loss_and_remembers_the_rest() {
        let folder = std::env::temp_dir().join(format!("shadowcut-export-{}", std::process::id()));
        let file = folder.join("export.json");
        assert!(read(&file).only_copy);
        let chosen = Choices {
            only_copy: false,
            height: 2,
            ..Choices::default()
        };
        write(&file, chosen).unwrap();
        assert_eq!(read(&file), chosen);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
