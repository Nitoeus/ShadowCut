//! What the right mouse button offers for a clip or a game.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use slint::{ComponentHandle, SharedString};

use crate::app::{App, in_window, with_app};
use crate::clip_bin;
use crate::clip_files::ClipFile;
use crate::clip_library::game_key;
use crate::clip_moves::Move;
use crate::clip_selection;
use crate::clip_texts::{counted, summary};
use crate::clips_page::{self, run};
use crate::covers;
use crate::drafts::DraftStore;
use crate::editor;
use crate::export_queue;
use crate::shell;
use crate::ui::{ClipAction, ClipMenuState};
use crate::viewer;

/// Large enough for the picture of a game after its sides were cut off.
const COVER_SOURCE_SIZE: i32 = 1024;

pub fn connect(app: &App) {
    let state = app.ui.global::<ClipMenuState>();
    state.on_choose(|id| with_app(|app| choose(app, id)));
    state.on_choose_selected(|| {
        with_app(|app| choose_files(app, clip_selection::files(app)));
    });
    state.on_choose_originals(|| {
        with_app(|app| choose_files(app, clips_page::originals(app)));
    });
    state.on_choose_game(|key| with_app(|app| choose_game(app, &key)));
    state.on_run(|action| with_app(|app| run_action(app, action)));
    state.on_rename(|name| with_app(|app| rename(app, &name)));
    state.on_delete(|| {
        with_app(|app| {
            let paths = chosen_paths(app);
            editor::change_files(app, paths.clone(), move || {
                let (moves, result) = clip_bin::recycle_all(&paths);
                // Some may be gone even if there was a problem.
                in_window(|app| {
                    clip_bin::deleted(app, moves);
                    clips_page::refresh(app);
                });
                (Vec::new(), result)
            });
        });
    });
    state.on_undo_delete(|| with_app(clip_bin::undo));
    state.on_remove_draft(|| {
        with_app(|app| {
            let paths = chosen_paths(app);
            editor::change_files(app, paths.clone(), move || {
                for path in &paths {
                    DraftStore::for_user().remove_all(path);
                }
                in_window(clips_page::refresh);
                (Vec::new(), Ok(()))
            });
        });
    });
    state.on_reset_cover(|| {
        with_app(|app| {
            let game = app.ui.global::<ClipMenuState>().get_game().to_string();
            if let Some(cover) = covers::chosen(&game) {
                run(cover, |cover| {
                    shell::recycle(cover)?;
                    in_window(clips_page::covers_changed);
                    Ok(())
                });
            }
        });
    });
}

/// Remembers the files themselves, because their places in the list change as
/// soon as a new clip is saved.
pub fn choose(app: &App, id: i32) {
    choose_files(app, clip_selection::files_with(app, id));
}

fn choose_files(app: &App, files: Vec<ClipFile>) {
    let state = app.ui.global::<ClipMenuState>();
    state.set_count(files.len() as i32);
    let game = files.first().map(|file| game_key(&file.game));
    let common = game.filter(|game| files.iter().all(|file| game_key(&file.game) == *game));
    state.set_source(common.unwrap_or_default().into());
    let favourites = &app.clips.favourites;
    state.set_is_favourite(files.iter().all(|file| favourites.contains(&file.path)));
    match files.as_slice() {
        [] => {}
        [file] => {
            state.set_has_draft(clips_page::has_draft(app, file));
            state.set_title(clips_page::title_of(app, file).into());
            state.set_details(clips_page::details_of(app, file).into());
            state.set_keeps_date(file.has_date());
            state.set_moves(file.moves_when_renamed());
        }
        files => {
            let texts = app.texts();
            let size = files.iter().map(|file| file.size).sum();
            state.set_has_draft(false);
            state.set_title(counted("clips.count_one", "clips.count", files.len(), &texts).into());
            state.set_details(summary(files.len(), size, &texts).into());
        }
    }
    app.clips.chosen.replace(files);
}

fn choose_game(app: &App, key: &SharedString) {
    let state = app.ui.global::<ClipMenuState>();
    state.set_game(key.clone());
    state.set_has_own_cover(covers::chosen(key).is_some());
    let is_pinned = clips_page::with_game(app, key, |game, _| game.is_pinned);
    state.set_is_pinned(is_pinned.unwrap_or_default());
}

fn run_action(app: &App, action: ClipAction) {
    match action {
        ClipAction::Edit => {
            if let Some(file) = app.clips.chosen.borrow().first() {
                clips_page::edit_file(app, file);
            }
        }
        ClipAction::Play => {
            let path = chosen_paths(app).into_iter().next();
            if let Some(path) = path {
                viewer::open(app, path);
            }
        }
        ClipAction::ShowInFolder => for_chosen(app, |file| shell::show_in_folder(&file.path)),
        ClipAction::Copy => copy(chosen_paths(app)),
        ClipAction::AddToEditor => editor::add_chosen(app),
        ClipAction::Shrink => {
            let files = app.clips.chosen.borrow().clone();
            export_queue::shrink(app, &files);
        }
        ClipAction::ToggleFavourite => clips_page::toggle_favourites(app, &chosen_paths(app)),

        ClipAction::UseAsCover => for_chosen(app, |file| {
            let picture = shell::picture(&file.path, COVER_SOURCE_SIZE)
                .context("Windows has no picture of this video")?;
            covers::use_picture(&game_key(&file.game), &picture)?;
            in_window(|app| {
                clips_page::covers_changed(app);
                app.toasts.info(app, "clips.cover_set", "clips.cover_hint");
            });
            Ok(())
        }),
    }
}

/// Puts the files on the clipboard.
pub fn copy(paths: Vec<PathBuf>) {
    run(PathBuf::new(), move |_| {
        shell::copy_files(&paths)?;
        in_window(|app| app.toasts.info(app, "clips.copied", "clips.copied_hint"));
        Ok(())
    });
}

fn chosen_paths(app: &App) -> Vec<PathBuf> {
    let files = app.clips.chosen.borrow();
    files.iter().map(|file| file.path.clone()).collect()
}

/// Runs a file operation for the clip whose menu was opened.
fn for_chosen(app: &App, action: impl FnOnce(&ClipFile) -> Result<()> + Send + 'static) {
    if let Some(file) = app.clips.chosen.borrow().first().cloned() {
        run(file.path.clone(), move |_| action(&file));
    }
}

fn rename(app: &App, name: &str) {
    // What was shown may differ from the file, such as a translated name.
    if name.trim() == app.ui.global::<ClipMenuState>().get_title().trim() {
        return;
    }
    let chosen = app.clips.chosen.borrow();
    let Some(file) = chosen.first() else {
        return;
    };
    // The name consists only of characters that Windows forbids.
    let Some(target) = file.renamed(name) else {
        app.toasts.problem(app, "clips.name_empty", name);
        return;
    };
    if target == file.path {
        return;
    }
    let path = file.path.clone();
    drop(chosen);
    editor::change_files(app, vec![path.clone()], move || {
        // Another spelling of the same name is no other file.
        let is_same =
            target.to_string_lossy().to_lowercase() == path.to_string_lossy().to_lowercase();
        // Renaming would replace the other clip without asking.
        if !is_same && target.exists() {
            in_window(move |app| {
                let name = target.file_name().unwrap_or_default().to_string_lossy();
                app.toasts.problem(app, "clips.name_taken", &name);
            });
            return (Vec::new(), Ok(()));
        }
        if let Err(error) = move_clip(&path, &target) {
            return (Vec::new(), Err(error));
        }
        let moves = vec![Move {
            from: path,
            to: target,
        }];
        let done = moves.clone();
        in_window(move |app| {
            clips_page::follow_favourites(app, &done);
            clips_page::refresh(app);
        });
        (moves, Ok(()))
    });
}

fn move_clip(path: &Path, target: &Path) -> Result<()> {
    if let Some(folder) = target.parent() {
        std::fs::create_dir_all(folder)?;
    }
    std::fs::rename(path, target)
        .with_context(|| format!("could not rename {}", path.display()))?;
    DraftStore::for_user().clip_moved(path, target)?;
    Ok(())
}
