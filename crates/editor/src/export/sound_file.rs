//! Writes only the sounds of the new clip.

use std::path::{Path, PathBuf};

use shadowcut_audio::{CHANNELS, SAMPLE_RATE};
use shadowcut_media::{SoundFile, SoundFormat};
use shadowcut_platform::clean_name;

use super::SoundLayout;
use super::sound::{BLOCK, heard_sounds};
use crate::edit::ClipEdit;
use crate::error::{EditorError, Result};
use crate::footage::Footage;
use crate::sound_program::SoundProgram;
use crate::sound_source::frame_at;
use shadowcut_audio::Mixer;

#[derive(Clone, Copy, Debug)]
pub struct SoundFileOptions {
    pub format: SoundFormat,
    /// Whether every sound gets a file of its own.
    pub sounds: SoundLayout,
}

/// Creates `target`, or files with similar names for separate sounds. Returns
/// all of them. `progress` receives values up to 1 and returns whether to
/// continue. Nothing is left behind after an error.
pub fn export_sounds(
    footage: &Footage,
    edit: &ClipEdit,
    options: SoundFileOptions,
    target: &Path,
    progress: impl FnMut(f32) -> bool,
) -> Result<Vec<PathBuf>> {
    let heard = heard_sounds(footage, edit);
    if heard.is_empty() {
        return Err(EditorError::Silent);
    }
    let outputs = match options.sounds {
        SoundLayout::Mixed => vec![(None, target.to_owned())],
        SoundLayout::Separate => {
            let names = heard
                .iter()
                .map(|&sound| footage.info().sounds[sound].as_deref());
            let paths = separate_paths(target, names);
            heard.iter().copied().map(Some).zip(paths).collect()
        }
    };
    let result = write(footage, edit, options.format, &outputs, progress);
    let paths = outputs.into_iter().map(|(_, path)| path);
    match result {
        Ok(()) => Ok(paths.collect()),
        Err(error) => {
            for path in paths {
                // Not all of them may exist yet.
                let _ = std::fs::remove_file(path);
            }
            Err(error)
        }
    }
}

/// `outputs` have the sound they contain, or none for all together.
fn write(
    footage: &Footage,
    edit: &ClipEdit,
    format: SoundFormat,
    outputs: &[(Option<usize>, PathBuf)],
    mut progress: impl FnMut(f32) -> bool,
) -> Result<()> {
    let mut files = outputs
        .iter()
        .map(|(sound, path)| {
            let file = SoundFile::create(path, format, SAMPLE_RATE, CHANNELS)?;
            Ok((*sound, file))
        })
        .collect::<Result<Vec<_>>>()?;
    let mut program = SoundProgram::new(footage)?;
    let mut mixer = Mixer::new();
    let mut mixed = Vec::new();
    let end = frame_at(edit.length()).max(1);
    loop {
        let tracks = program.read(edit, BLOCK as usize)?;
        if tracks.iter().all(Vec::is_empty) {
            break;
        }
        mixer.mix(tracks, &mut mixed);
        for (sound, file) in &mut files {
            file.write(sound.map_or(&mixed, |sound| &tracks[sound]))?;
        }
        if !progress(program.position() as f32 / end as f32) {
            return Err(EditorError::Cancelled);
        }
    }
    for (_, file) in files {
        file.finish()?;
    }
    Ok(())
}

/// Adds the name of each sound to the name of the file. No path exists yet.
fn separate_paths<'a>(target: &Path, names: impl Iterator<Item = Option<&'a str>>) -> Vec<PathBuf> {
    let stem = target.file_stem().unwrap_or_default().to_string_lossy();
    let extension = target.extension().unwrap_or_default().to_string_lossy();
    let mut paths: Vec<PathBuf> = Vec::new();
    for (index, name) in names.enumerate() {
        let name = name.and_then(clean_name);
        let name = name.unwrap_or_else(|| (index + 1).to_string());
        let path_of = |number: u32| {
            let number = match number {
                1 => String::new(),
                _ => format!(" ({number})"),
            };
            target.with_file_name(format!("{stem} - {name}{number}.{extension}"))
        };
        let path = (1..)
            .map(path_of)
            .find(|path| !paths.contains(path) && !path.exists());
        paths.extend(path);
    }
    paths
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn separate_files_are_named_after_their_sounds() {
        let names = [Some("Game"), Some("AC/DC: Live"), None, Some("Game")];
        let paths = separate_paths(Path::new("Clips/Duel Sound.mp3"), names.into_iter());
        let names: Vec<_> = paths.iter().filter_map(|path| path.file_name()).collect();
        assert_eq!(
            names,
            [
                "Duel Sound - Game.mp3",
                "Duel Sound - ACDC Live.mp3",
                "Duel Sound - 3.mp3",
                "Duel Sound - Game (2).mp3",
            ]
        );
    }
}
