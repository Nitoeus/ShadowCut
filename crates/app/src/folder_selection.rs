//! The folders that the user marked, and how they are deleted together.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashSet};
use std::path::PathBuf;

use slint::{ComponentHandle, Model, VecModel};

use crate::app::{App, in_window, with_app};
use crate::clip_bin;
use crate::clip_files::{self, ClipFile};
use crate::clip_library::Game;
use crate::clip_selection;
use crate::clip_texts::{counted, game_title, summary};
use crate::clips_page;
use crate::editor;
use crate::ui::{ClipMenuState, ClipsState, GameView};

/// The keys of the marked folders.
#[derive(Default)]
pub struct FolderSelection {
    keys: RefCell<HashSet<String>>,
    /// Where the next range starts.
    anchor: RefCell<Option<String>>,
    /// Those that the open question is about.
    chosen: RefCell<Vec<String>>,
}

impl FolderSelection {
    pub fn contains(&self, key: &str) -> bool {
        self.keys.borrow().contains(key)
    }

    /// Lets go of folders that are gone.
    pub fn keep_only(&self, games: &[Game]) {
        self.keys
            .borrow_mut()
            .retain(|key| games.iter().any(|game| game.key == *key));
    }
}

pub fn connect(app: &App) {
    let state = app.ui.global::<ClipsState>();
    state.on_select_folder(|key| with_app(|app| toggle(app, &key)));
    state.on_select_folders_to(|key| with_app(|app| select_to(app, &key)));
    state.on_select_all_folders(|| with_app(select_all));
    state.on_select_no_folders(|| with_app(select_none));
    let menu = app.ui.global::<ClipMenuState>();
    menu.on_choose_folders(|key| with_app(|app| choose(app, &key)));
    menu.on_delete_folders(|| with_app(delete));
}

fn toggle(app: &App, key: &str) {
    let selection = &app.clips.folder_selection;
    let mut keys = selection.keys.borrow_mut();
    if !keys.remove(key) {
        keys.insert(key.to_owned());
    }
    drop(keys);
    selection.anchor.replace(Some(key.to_owned()));
    changed(app);
}

/// Marks everything from the last marked folder to this one.
fn select_to(app: &App, key: &str) {
    let selection = &app.clips.folder_selection;
    let all: Vec<String> = keys_in_order(app);
    let place = |wanted: &str| all.iter().position(|key| key == wanted);
    let Some(to) = place(key) else {
        return;
    };
    let from = selection.anchor.borrow().as_deref().and_then(place);
    let from = from.unwrap_or(to);
    let range = all[from.min(to)..=from.max(to)].iter().cloned();
    selection.keys.borrow_mut().extend(range);
    if selection.anchor.borrow().is_none() {
        selection.anchor.replace(Some(key.to_owned()));
    }
    changed(app);
}

fn select_all(app: &App) {
    let all = keys_in_order(app).into_iter().collect();
    app.clips.folder_selection.keys.replace(all);
    changed(app);
}

pub fn select_none(app: &App) {
    let selection = &app.clips.folder_selection;
    selection.anchor.replace(None);
    if !selection.keys.take().is_empty() {
        show(app);
    }
}

fn keys_in_order(app: &App) -> Vec<String> {
    app.clips
        .games()
        .iter()
        .map(|game| game.key.clone())
        .collect()
}

/// Folders and clips are never marked together, so it is always clear what a
/// key such as Delete is meant for.
fn changed(app: &App) {
    clip_selection::select_none(app);
    show(app);
}

/// Marks the tiles and tells how many there are.
pub fn show(app: &App) {
    let selection = &app.clips.folder_selection;
    let views = app.ui.global::<ClipsState>().get_games();
    if let Some(views) = views.as_any().downcast_ref::<VecModel<GameView>>() {
        for (row, view) in views.iter().enumerate() {
            let selected = selection.contains(&view.key);
            if view.selected != selected {
                views.set_row_data(row, GameView { selected, ..view });
            }
        }
    }
    let count = selection.keys.borrow().len();
    let state = app.ui.global::<ClipsState>();
    state.set_selected_folders(count as i32);
    state.set_selected_folders_text(
        counted(
            "clips.folders_selected_one",
            "clips.folders_selected",
            count,
            &app.texts(),
        )
        .into(),
    );
}

/// Remembers what to delete: all marked folders if `key` is one of them or
/// empty, and otherwise only that one.
fn choose(app: &App, key: &str) {
    let selection = &app.clips.folder_selection;
    let is_about_marked = key.is_empty() || selection.contains(key);
    if !is_about_marked {
        select_none(app);
    }
    let texts = app.texts();
    let files = app.clips.files();
    let games = app.clips.games();
    let chosen: Vec<&Game> = games
        .iter()
        .filter(|game| {
            if is_about_marked {
                selection.contains(&game.key)
            } else {
                game.key == key
            }
        })
        .collect();
    let count = chosen.iter().map(|game| game.clips.len()).sum();
    let size = chosen
        .iter()
        .flat_map(|game| &game.clips)
        .map(|&index| files[index].size)
        .sum();
    let name = match chosen.as_slice() {
        [game] => game_title(&game.title, &texts),
        _ => counted("clips.folder_one", "clips.folders", chosen.len(), &texts),
    };
    let state = app.ui.global::<ClipMenuState>();
    state.set_folder_count(chosen.len() as i32);
    state.set_folder_details(format!("{name} · {}", summary(count, size, &texts)).into());
    let keys = chosen.iter().map(|game| game.key.clone()).collect();
    selection.chosen.replace(keys);
}

/// The clips of these folders, and the folders themselves. Clips in one of the
/// older shared folders do not take that one along.
fn contents(games: &[Game], files: &[ClipFile], keys: &[String]) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut clips = Vec::new();
    let mut folders = BTreeSet::new();
    for game in games.iter().filter(|game| keys.contains(&game.key)) {
        folders.insert(game.folder.clone());
        for &index in &game.clips {
            clips.push(files[index].path.clone());
            // Different spellings of a game have different folders.
            folders.extend(files[index].own_folder());
        }
    }
    (clips, folders.into_iter().collect())
}

/// Puts the clips of the chosen folders into the recycle bin, and then every
/// folder that has nothing else in it.
fn delete(app: &App) {
    let keys = app.clips.folder_selection.chosen.take();
    let (clips, folders) = contents(&app.clips.games(), &app.clips.files(), &keys);
    if folders.is_empty() {
        return;
    }
    select_none(app);
    editor::change_files(app, clips.clone(), move || {
        let (moves, mut result) = clip_bin::recycle_all(&clips);
        let (mut kept, mut empty) = (Vec::new(), Vec::new());
        for folder in folders.into_iter().filter(|folder| folder.is_dir()) {
            if !clip_files::is_empty(&folder) {
                kept.push(folder.file_name().unwrap_or_default().to_owned());
            } else if std::fs::remove_dir(&folder).is_err() {
                // Only hidden files are worth a place in the recycle bin.
                empty.push(folder);
            }
        }
        result = result.and(clip_bin::recycle_all(&empty).1);
        in_window(move |app| {
            clip_bin::deleted(app, moves);
            // A clip that could not go already has its own message.
            if result.is_ok() && !kept.is_empty() {
                let names: Vec<_> = kept.iter().map(|name| name.to_string_lossy()).collect();
                app.toasts
                    .problem(app, "clips.folders_kept", &names.join(", "));
            }
            if let Err(error) = &result {
                clips_page::report(error);
            }
            clips_page::refresh(app);
        });
        (Vec::new(), Ok(()))
    });
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::time::SystemTime;

    use super::*;
    use crate::clip_files::{ClipKind, Found};
    use crate::clip_library;

    #[test]
    fn a_folder_goes_with_all_spellings_but_not_with_shared_ones() {
        let file = |path: &str, game: &str| ClipFile {
            path: path.into(),
            kind: ClipKind::Replay,
            game: game.to_owned(),
            title: game.to_owned(),
            modified: SystemTime::UNIX_EPOCH,
            size: 1,
        };
        let files = vec![
            file(r"V\Doom Eternal\a.mp4", "Doom Eternal"),
            file(r"V\DoomEternal\b.mp4", "DoomEternal"),
            file(r"V\Replays\c.mp4", "Doom Eternal"),
            file(r"V\Portal\d.mp4", "Portal"),
        ];
        let found = Found {
            clips: files.clone(),
            ..Found::default()
        };
        let games = clip_library::games(&found, &[], &[]);
        let (clips, folders) = contents(&games, &files, &["doometernal".to_owned()]);
        assert_eq!(clips.len(), 3);
        assert_eq!(
            folders,
            [r"V\Doom Eternal", r"V\DoomEternal"].map(|folder| Path::new(folder).to_owned())
        );
    }
}
