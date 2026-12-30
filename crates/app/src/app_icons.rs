//! Finds something with the icon of a game: its shortcut, or its program.

use std::cell::LazyCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, PoisonError};

use shadowcut_config::replace_file;
use shadowcut_platform::{ENGINE_ENDINGS, app_data_folder, find_program, running_programs};

use crate::clip_library::{Game, game_key};

/// Shortcuts lie at most this many folders deep in the start menu.
const DEPTH: usize = 3;

/// Read once, because the start menu rarely changes.
static SHORTCUTS: LazyLock<HashMap<String, PathBuf>> = LazyLock::new(|| {
    let mut found = HashMap::new();
    for folder in shortcut_folders() {
        collect(&folder, DEPTH, &mut found);
    }
    found
});

/// Programs that were seen while they were running, by the key of their game.
static PROGRAMS: LazyLock<Mutex<HashMap<String, PathBuf>>> = LazyLock::new(|| {
    let text = std::fs::read_to_string(programs_file()).unwrap_or_default();
    Mutex::new(serde_json::from_str(&text).unwrap_or_default())
});

/// Tells each game where its icon is. Takes a moment, so not for the thread of
/// the window.
pub fn find(games: &mut [Game]) {
    let mut programs = PROGRAMS.lock().unwrap_or_else(PoisonError::into_inner);
    // Listing them takes a moment, so it is done once for all games, and only if
    // one of them has no icon.
    let running = LazyCell::new(running_programs);
    let mut is_new = false;
    for game in games {
        let known = programs.get(&game.key).filter(|path| path.is_file());
        game.icon = SHORTCUTS.get(&game.key).or(known).cloned();
        if game.icon.is_none()
            && let Some(program) = program_of(&game.title, &running)
        {
            programs.insert(game.key.clone(), program.clone());
            game.icon = Some(program);
            is_new = true;
        }
    }
    if is_new && let Ok(text) = serde_json::to_string(&*programs) {
        // If this fails, they are found again the next time.
        let _ = replace_file(&programs_file(), &text);
    }
}

/// The running program of a game, which may also have the name of its engine.
fn program_of(title: &str, running: &HashSet<String>) -> Option<PathBuf> {
    let endings = [""].into_iter().chain(ENGINE_ENDINGS);
    endings
        .map(|ending| format!("{title}{ending}").to_lowercase())
        .filter(|name| running.contains(name))
        .find_map(|name| find_program(&name))
}

fn programs_file() -> PathBuf {
    app_data_folder().join("programs.json")
}

fn shortcut_folders() -> Vec<PathBuf> {
    [
        ("APPDATA", r"Microsoft\Windows\Start Menu\Programs"),
        ("ProgramData", r"Microsoft\Windows\Start Menu\Programs"),
        ("USERPROFILE", "Desktop"),
        ("PUBLIC", "Desktop"),
    ]
    .into_iter()
    .filter_map(|(variable, folder)| Some(PathBuf::from(std::env::var_os(variable)?).join(folder)))
    .collect()
}

fn collect(folder: &Path, depth: usize, found: &mut HashMap<String, PathBuf>) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for path in entries.filter_map(|entry| Some(entry.ok()?.path())) {
        if path.is_dir() {
            if depth > 0 {
                collect(&path, depth - 1, found);
            }
        } else if is_shortcut(&path)
            && let Some(name) = path.file_stem()
        {
            let key = game_key(&name.to_string_lossy());
            found.entry(key).or_insert(path);
        }
    }
}

fn is_shortcut(path: &Path) -> bool {
    let extension = path.extension().unwrap_or_default();
    ["lnk", "url"]
        .iter()
        .any(|known| extension.eq_ignore_ascii_case(known))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_only_for_programs_that_run() {
        let own = std::env::current_exe().unwrap();
        let title = own.file_stem().unwrap().to_string_lossy().to_uppercase();
        assert_eq!(program_of(&title, &HashSet::new()), None);
        let found = program_of(&title, &running_programs()).unwrap();
        assert_eq!(found.file_name(), own.file_name());
    }

    #[test]
    fn finds_shortcuts_by_the_key_of_their_game() {
        let root = std::env::temp_dir().join(format!("shadowcut-icons-{}", std::process::id()));
        std::fs::create_dir_all(root.join("Steam")).unwrap();
        std::fs::write(root.join("Steam").join("ELDEN RING.URL"), "").unwrap();
        std::fs::write(root.join("Notes.txt"), "").unwrap();
        let mut found = HashMap::new();
        collect(&root, 0, &mut found);
        assert!(found.is_empty());
        collect(&root, 1, &mut found);
        assert_eq!(found.len(), 1);
        assert!(found.contains_key(&game_key("Elden Ring")));
        std::fs::remove_dir_all(root).unwrap();
    }
}
