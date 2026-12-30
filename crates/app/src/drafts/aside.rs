//! Keeps drafts whose clips are missing, because these may come back.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use shadowcut_config::ConfigError;

use super::{DraftStore, key};

/// How the names of these files end. There is at most one for each clip.
const ENDING: &str = ".aside";

impl DraftStore {
    /// Makes room for a newer draft. Only the last one is kept.
    pub fn set_aside(&self, clip: &Path) -> Result<(), ConfigError> {
        match std::fs::rename(self.file(clip), self.file_aside(clip)) {
            // It is already aside, but the newer one could not be saved.
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
            result => result.map_err(ConfigError::Write),
        }
    }

    /// Without a newer draft, the one that was set aside gets its place again.
    pub(super) fn bring_back(&self, clip: &Path) {
        let file = self.file(clip);
        if file.try_exists().is_ok_and(|exists| !exists) {
            // Most clips have none. Otherwise it just stays aside.
            let _ = std::fs::rename(self.file_aside(clip), file);
        }
    }

    /// Also removes the draft that was set aside.
    pub fn remove_all(&self, clip: &Path) {
        self.remove(clip);
        // Most clips have none.
        let _ = std::fs::remove_file(self.file_aside(clip));
    }

    /// The place of a draft after its first clip got another name. What was set
    /// aside stays aside.
    pub(super) fn file_like(&self, file: &Path, clip: &Path) -> PathBuf {
        let name = file.file_stem().unwrap_or_default();
        if name.to_string_lossy().ends_with(ENDING) {
            self.file_aside(clip)
        } else {
            self.file(clip)
        }
    }

    fn file_aside(&self, clip: &Path) -> PathBuf {
        self.folder.join(format!("{}{ENDING}.json", key(clip)))
    }
}

/// The key in the name of a file.
pub(super) fn key_of(file: &Path) -> Option<String> {
    let name = file.file_stem()?.to_string_lossy();
    Some(name.strip_suffix(ENDING).unwrap_or(&name).to_owned())
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::drafts::Draft;

    /// Clips with drafts that only differ in how many clips they use.
    struct Clips {
        folder: PathBuf,
        store: DraftStore,
    }

    impl Clips {
        fn new(name: &str) -> Self {
            let folder =
                std::env::temp_dir().join(format!("shadowcut-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&folder).unwrap();
            for name in ["Clip.mp4", "Other.mp4"] {
                std::fs::write(folder.join(name), name).unwrap();
            }
            let store = DraftStore::at(folder.join("drafts"));
            Self { folder, store }
        }

        fn save(&self, names: &[&str]) {
            let paths: Vec<_> = names.iter().map(|name| self.folder.join(name)).collect();
            let files = paths.iter().map(|path| (path.as_path(), false));
            let edit = r#"{"clips":[],"pictures":[],"tracks":[],"order":[],"next_id":0}"#;
            let draft = Draft::new(files, serde_json::from_str(edit).unwrap());
            self.store.save(&draft).unwrap();
        }

        fn set_aside(&self, name: &str) {
            self.store.set_aside(&self.folder.join(name)).unwrap();
        }

        fn rename(&self, from: &str, to: &str) {
            let (from, to) = (self.folder.join(from), self.folder.join(to));
            std::fs::rename(&from, &to).unwrap();
            self.store.clip_moved(&from, &to).unwrap();
        }

        /// How many clips the draft uses, and whether all of them are there.
        fn load(&self, name: &str) -> Option<(usize, bool)> {
            let draft = self.store.load(&self.folder.join(name))?;
            Some((draft.clips().len(), draft.is_complete()))
        }
    }

    impl Drop for Clips {
        fn drop(&mut self) {
            // Only temporary files would stay.
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }

    #[test]
    fn a_draft_waits_until_its_clips_are_back() {
        let clips = Clips::new("waiting");
        clips.save(&["Clip.mp4", "Other.mp4"]);
        let (other, away) = (clips.folder.join("Other.mp4"), clips.folder.join("Away"));
        std::fs::rename(&other, &away).unwrap();
        assert_eq!(clips.load("Clip.mp4"), Some((2, false)));
        clips.set_aside("Clip.mp4");
        // Nothing gets lost if the newer one could not be saved the first time.
        clips.set_aside("Clip.mp4");
        clips.save(&["Clip.mp4"]);

        // The newer one counts, even if the clips are back.
        std::fs::rename(&away, &other).unwrap();
        assert_eq!(clips.load("Clip.mp4"), Some((1, true)));
        clips.store.remove(&clips.folder.join("Clip.mp4"));
        assert_eq!(clips.store.keys().len(), 1);
        assert_eq!(clips.load("Clip.mp4"), Some((2, true)));
    }

    #[test]
    fn what_was_set_aside_follows_its_clips() {
        let clips = Clips::new("aside");
        clips.save(&["Clip.mp4", "Other.mp4"]);
        clips.set_aside("Clip.mp4");
        clips.save(&["Clip.mp4"]);
        clips.rename("Other.mp4", "Second.mp4");
        clips.rename("Clip.mp4", "First.mp4");
        let first = clips.folder.join("First.mp4");
        assert_eq!(clips.store.keys(), HashSet::from([key(&first)]));
        assert_eq!(clips.load("First.mp4"), Some((1, true)));
        clips.store.remove(&first);
        assert_eq!(clips.load("First.mp4"), Some((2, true)));

        clips.set_aside("First.mp4");
        clips.save(&["First.mp4"]);
        clips.store.remove_all(&first);
        assert!(clips.store.keys().is_empty() && clips.load("First.mp4").is_none());
    }
}
