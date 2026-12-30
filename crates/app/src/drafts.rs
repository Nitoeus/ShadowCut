//! Keeps unfinished edits, so cutting a clip can continue another day.

mod aside;

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use shadowcut_config::{ConfigError, replace_file};
use shadowcut_editor::{ClipEdit, SavedClip, SavedEdit};
use shadowcut_platform::app_data_folder;

/// The edit of one or more clips. It belongs to the first one.
#[derive(Serialize, Deserialize)]
pub struct Draft {
    clips: Vec<DraftClip>,
    pub edit: SavedEdit,
}

#[derive(Serialize, Deserialize)]
struct DraftClip {
    path: PathBuf,
    /// Tells whether the file is still the same. Music that was already missing
    /// has none.
    size: u64,
    /// Drafts from before have no music.
    #[serde(default)]
    is_music: bool,
}

impl Draft {
    /// `clips` come with whether they are music.
    pub fn new<'a>(clips: impl Iterator<Item = (&'a Path, bool)>, edit: ClipEdit) -> Self {
        Self {
            clips: clips
                .map(|(path, is_music)| DraftClip {
                    is_music,
                    size: size_of_file(path).unwrap_or(0),
                    path: path.to_owned(),
                })
                .collect(),
            edit: SavedEdit::Current(edit),
        }
    }

    pub fn clips(&self) -> Vec<SavedClip> {
        let clips = self.clips.iter().map(|clip| SavedClip {
            path: clip.path.clone(),
            is_music: clip.is_music,
            is_there: clip.is_there(),
        });
        clips.collect()
    }

    /// Whether all clips are still where they were. Music may be missing.
    pub fn is_complete(&self) -> bool {
        let mut clips = self.clips.iter().filter(|clip| !clip.is_music);
        clips.all(DraftClip::is_there)
    }
}

impl DraftClip {
    fn is_there(&self) -> bool {
        let size = size_of_file(&self.path);
        size == Some(self.size) || (self.is_music && self.size == 0 && size.is_some())
    }
}

fn size_of_file(path: &Path) -> Option<u64> {
    std::fs::metadata(path).ok().map(|metadata| metadata.len())
}

/// The folder with one file per draft.
pub struct DraftStore {
    folder: PathBuf,
}

impl DraftStore {
    pub fn for_user() -> Self {
        Self::at(app_data_folder().join("drafts"))
    }

    pub fn at(folder: PathBuf) -> Self {
        Self { folder }
    }

    pub fn load(&self, clip: &Path) -> Option<Draft> {
        self.bring_back(clip);
        let draft = read_draft(&self.file(clip))?;
        // Two paths could have the same key.
        let first = draft.clips.first()?;
        (key(&first.path) == key(clip) && same_path(&first.path, clip)).then_some(draft)
    }

    pub fn save(&self, draft: &Draft) -> Result<(), ConfigError> {
        let Some(first) = draft.clips.first() else {
            return Ok(());
        };
        replace_file(&self.file(&first.path), &serde_json::to_string(draft)?)
    }

    /// Removes the newest draft. See [`Self::remove_all`].
    pub fn remove(&self, clip: &Path) {
        // There may be no draft.
        let _ = std::fs::remove_file(self.file(clip));
    }

    /// Keeps all drafts that use a clip after it got another name.
    pub fn clip_moved(&self, from: &Path, to: &Path) -> Result<(), ConfigError> {
        let Ok(entries) = std::fs::read_dir(&self.folder) else {
            return Ok(());
        };
        for file in entries.filter_map(|entry| Some(entry.ok()?.path())) {
            let Some(mut draft) = read_draft(&file) else {
                continue;
            };
            let mut is_used = false;
            for clip in &mut draft.clips {
                if same_path(&clip.path, from) {
                    clip.path = to.to_owned();
                    is_used = true;
                }
            }
            let (true, Some(first)) = (is_used, draft.clips.first()) else {
                continue;
            };
            // The first clip gives the draft its name.
            let target = self.file_like(&file, &first.path);
            replace_file(&target, &serde_json::to_string(&draft)?)?;
            if target != file {
                // It was saved with the new name.
                let _ = std::fs::remove_file(file);
            }
        }
        Ok(())
    }

    /// The keys of all clips with a draft.
    pub fn keys(&self) -> HashSet<String> {
        let Ok(entries) = std::fs::read_dir(&self.folder) else {
            return HashSet::new();
        };
        entries
            .filter_map(|entry| Some(entry.ok()?.path()))
            .filter_map(|path| aside::key_of(&path))
            .collect()
    }

    fn file(&self, clip: &Path) -> PathBuf {
        self.folder.join(key(clip)).with_extension("json")
    }
}

fn read_draft(file: &Path) -> Option<Draft> {
    let text = std::fs::read_to_string(file).ok()?;
    serde_json::from_str(&text).ok()
}

/// A short name for the path of a clip, the same in every version (FNV-1a).
pub fn key(clip: &Path) -> String {
    let hash = plain(clip)
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        });
    format!("{hash:016x}")
}

fn same_path(a: &Path, b: &Path) -> bool {
    plain(a) == plain(b)
}

/// Windows does not distinguish large and small letters.
fn plain(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_an_edit_until_the_clip_changes() {
        let folder = std::env::temp_dir().join(format!("shadowcut-drafts-{}", std::process::id()));
        let store = DraftStore::at(folder.join("drafts"));
        std::fs::create_dir_all(&folder).unwrap();
        let clip = folder.join("Clip.mp4");
        std::fs::write(&clip, "video").unwrap();
        assert!(store.load(&clip).is_none() && store.keys().is_empty());

        let edit = r#"{"clips":[{"start":0,"end":5000000}],"pictures":[],"tracks":[],"order":[],"next_id":7}"#;
        let edit: ClipEdit = serde_json::from_str(edit).unwrap();
        store
            .save(&Draft::new(
                [(clip.as_path(), false)].into_iter(),
                edit.clone(),
            ))
            .unwrap();
        let draft = store.load(&folder.join("CLIP.mp4")).unwrap();
        assert!(matches!(&draft.edit, SavedEdit::Current(saved) if *saved == edit));
        assert_eq!(draft.clips()[0].path, clip);
        assert!(draft.is_complete());
        assert!(store.keys().contains(&key(&clip)));

        let renamed = folder.join("Better name.mp4");
        std::fs::rename(&clip, &renamed).unwrap();
        store.clip_moved(&clip, &renamed).unwrap();
        assert!(store.load(&clip).is_none());
        assert!(store.load(&renamed).unwrap().is_complete());
        assert_eq!(store.keys().len(), 1);
        std::fs::rename(&renamed, &clip).unwrap();
        store.clip_moved(&renamed, &clip).unwrap();

        std::fs::write(&clip, "another video").unwrap();
        assert!(!store.load(&clip).unwrap().is_complete());
        store.remove(&clip);
        assert!(store.load(&clip).is_none());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_draft_can_be_opened_without_its_music() {
        let folder = std::env::temp_dir().join(format!("shadowcut-music-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (clip, song) = (folder.join("Clip.mp4"), folder.join("Song.mp3"));
        std::fs::write(&clip, "video").unwrap();
        std::fs::write(&song, "music").unwrap();
        let edit = r#"{"clips":[],"pictures":[],"tracks":[],"order":[],"next_id":0}"#;
        let edit: ClipEdit = serde_json::from_str(edit).unwrap();
        let files = [(clip.as_path(), false), (song.as_path(), true)];
        let draft = Draft::new(files.into_iter(), edit);
        assert!(draft.is_complete() && draft.clips()[1].is_there);
        std::fs::remove_file(&song).unwrap();
        assert!(draft.is_complete() && !draft.clips()[1].is_there);
        std::fs::remove_file(&clip).unwrap();
        assert!(!draft.is_complete());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
