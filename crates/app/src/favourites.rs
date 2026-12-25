//! The clips that the user marked with a star.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use anyhow::Result;
use shadowcut_config::replace_file;
use shadowcut_platform::app_data_folder;

use crate::clip_moves::Move;

/// Only used by the thread of the window. Clips that are gone keep their star,
/// because they may come back from the recycle bin.
pub struct Favourites {
    file: PathBuf,
    clips: RefCell<BTreeSet<String>>,
}

impl Default for Favourites {
    fn default() -> Self {
        Self::at(app_data_folder().join("favourites.json"))
    }
}

impl Favourites {
    fn at(file: PathBuf) -> Self {
        // Without the file or with a damaged one, there are no favourites.
        let clips = std::fs::read_to_string(&file)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        Self {
            file,
            clips: RefCell::new(clips),
        }
    }

    pub fn contains(&self, clip: &Path) -> bool {
        self.clips.borrow().contains(&key(clip))
    }

    /// Gives all of these clips a star, or takes it away if all have one.
    pub fn toggle(&self, clips: &[PathBuf]) -> Result<()> {
        let has_all = clips.iter().all(|clip| self.contains(clip));
        self.change(|known| {
            for clip in clips {
                if has_all {
                    known.remove(&key(clip));
                } else {
                    known.insert(key(clip));
                }
            }
        })
    }

    /// Keeps the stars of clips that got another name or folder.
    pub fn follow(&self, moves: &[Move]) -> Result<()> {
        self.change(|known| {
            for Move { from, to } in moves {
                if known.remove(&key(from)) {
                    known.insert(key(to));
                }
            }
        })
    }

    fn change(&self, change: impl FnOnce(&mut BTreeSet<String>)) -> Result<()> {
        let mut clips = self.clips.borrow().clone();
        change(&mut clips);
        if clips == *self.clips.borrow() {
            return Ok(());
        }
        replace_file(&self.file, &serde_json::to_string(&clips)?)?;
        self.clips.replace(clips);
        Ok(())
    }
}

/// Windows does not distinguish large and small letters.
fn key(clip: &Path) -> String {
    clip.to_string_lossy().to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stars_stay_with_their_clips() {
        let folder =
            std::env::temp_dir().join(format!("shadowcut-favourites-{}", std::process::id()));
        let file = folder.join("favourites.json");
        let [one, two, moved] = ["one.mp4", "two.mp4", "moved.mp4"].map(PathBuf::from);
        let stars = Favourites::at(file.clone());
        stars.toggle(std::slice::from_ref(&one)).unwrap();
        // One of them has none yet, so both get one.
        stars.toggle(&[one.clone(), two.clone()]).unwrap();
        assert!(stars.contains(&one) && stars.contains(Path::new("TWO.mp4")));

        let renamed = Move {
            from: one.clone(),
            to: moved.clone(),
        };
        stars.follow(&[renamed]).unwrap();
        let stars = Favourites::at(file);
        assert!(!stars.contains(&one) && stars.contains(&moved));

        stars.toggle(&[two.clone(), moved]).unwrap();
        assert!(!stars.contains(&two));
        std::fs::remove_dir_all(folder).unwrap();
    }
}
