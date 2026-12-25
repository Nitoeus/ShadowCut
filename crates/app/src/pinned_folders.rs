//! The folders that the user keeps in front of the others.

use std::path::{Path, PathBuf};

use anyhow::Result;
use shadowcut_config::replace_file;
use shadowcut_platform::app_data_folder;

use crate::clip_library::game_key;

/// The keys of the pinned folders, the first one in front.
pub fn load() -> Vec<String> {
    read(&file())
}

/// Pins a folder behind the ones that already are, or lets it go again.
pub fn toggle(key: &str) -> Result<()> {
    toggle_in(&file(), key)
}

fn file() -> PathBuf {
    app_data_folder().join("pinned-folders.json")
}

fn read(file: &Path) -> Vec<String> {
    // Without the file or with a damaged one, no folder is pinned.
    let keys: Vec<String> = std::fs::read_to_string(file)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    // Older keys may be longer than they are now.
    keys.iter().map(|key| game_key(key)).collect()
}

fn toggle_in(file: &Path, key: &str) -> Result<()> {
    let mut keys = read(file);
    match keys.iter().position(|pinned| pinned == key) {
        Some(index) => {
            keys.remove(index);
        }
        None => keys.push(key.to_owned()),
    }
    Ok(replace_file(file, &serde_json::to_string(&keys)?)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_the_order() {
        let folder = std::env::temp_dir().join(format!("shadowcut-pinned-{}", std::process::id()));
        let file = folder.join("pinned.json");
        assert!(read(&file).is_empty());
        for key in ["doom", "best", "portal", "doom", "doom"] {
            toggle_in(&file, key).unwrap();
        }
        assert_eq!(read(&file), ["best", "portal", "doom"]);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
