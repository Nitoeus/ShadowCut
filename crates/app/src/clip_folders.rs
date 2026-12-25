//! What the user does with the folders of the clips.

use std::path::PathBuf;

use anyhow::{Result, bail};
use shadowcut_platform::clean_name;
use slint::ComponentHandle;

use crate::app::{App, in_window, with_app};
use crate::clip_files::{self, ClipFile};
use crate::clip_library::{Game, game_key};
use crate::clip_moves::{self, Move};
use crate::clip_selection;
use crate::clip_texts::{counted, game_title};
use crate::clips_page::{self, run};
use crate::drafts::DraftStore;
use crate::editor;
use crate::pinned_folders;
use crate::shell;
use crate::ui::{ClipMenuState, ClipsState};

pub fn connect(app: &App) {
    let state = app.ui.global::<ClipsState>();
    state.on_open_folder(|key| with_app(|app| open(app, &key)));
    let menu = app.ui.global::<ClipMenuState>();
    menu.on_create_folder(|name, moves| with_app(|app| create(app, &name, moves)));
    menu.on_move_to(|key| with_app(|app| move_chosen(app, &key)));
    menu.on_pin(|| {
        with_app(|app| {
            let key = app.ui.global::<ClipMenuState>().get_game();
            run(PathBuf::from(key.as_str()), move |_| {
                pinned_folders::toggle(&key)?;
                in_window(clips_page::refresh);
                Ok(())
            });
        });
    });
    menu.on_delete_folder(|| with_app(delete_empty));
}

/// Opens the folder of a game, or the one with all games.
fn open(app: &App, key: &str) {
    let folder = clips_page::with_game(app, key, |game, files| {
        // Older clips are not in the folder of their game.
        let newest = game.clips.first();
        newest
            .and_then(|&index| files[index].path.parent())
            .unwrap_or(&game.folder)
            .to_owned()
    });
    let folder = folder.unwrap_or_else(|| root(app));
    std::thread::spawn(move || {
        let _com = shadowcut_platform::ComGuard::for_shell();
        // The folder does not exist before the first clip is saved.
        let opened = std::fs::create_dir_all(&folder)
            .map_err(anyhow::Error::from)
            .and_then(|()| shell::open_folder(&folder));
        if let Err(error) = opened {
            let reason = format!("{error:#}");
            in_window(move |app| app.toasts.problem(app, "clips.folder_failed", &reason));
        }
    });
}

fn root(app: &App) -> PathBuf {
    app.settings.borrow().output_folder.clone()
}

/// Creates a folder of the user, and moves the chosen clips there if wanted.
fn create(app: &App, name: &str, moves: bool) {
    // The name consists only of characters that Windows forbids.
    let Some(name) = clean_name(name) else {
        app.toasts.problem(app, "clips.name_empty", name);
        return;
    };
    let folder = root(app).join(&name);
    if clip_files::is_reserved(&folder) {
        app.toasts.problem(app, "clips.folder_reserved", &name);
        return;
    }
    let key = game_key(&name);
    if let Some(title) = clips_page::with_game(app, &key, |game, _| game.title.clone()) {
        if moves {
            move_chosen(app, &key);
        } else {
            let title = game_title(&title, &app.texts());
            app.toasts.problem(app, "clips.folder_exists", &title);
        }
        return;
    }
    app.clips.new_folder.replace(Some(key));
    if moves {
        // Moving creates the folder.
        let files = app.clips.chosen.borrow().clone();
        move_to(app, folder, name, files);
        return;
    }
    run(folder, |folder| {
        std::fs::create_dir_all(folder)?;
        in_window(|app| {
            clips_page::refresh(app);
            app.toasts
                .info(app, "clips.folder_created", "clips.folder_created_hint");
        });
        Ok(())
    });
}

/// Moves the clips that the user dragged or whose menu was opened.
pub fn move_chosen(app: &App, key: &str) {
    let target = clips_page::with_game(app, key, |game: &Game, _| {
        (game.folder.clone(), game_title(&game.title, &app.texts()))
    });
    if let Some((folder, title)) = target {
        // Clips in one of the older folders already belong to the game.
        let files = app.clips.chosen.borrow();
        let files = files.iter().filter(|file| game_key(&file.game) != key);
        move_to(app, folder, title, files.cloned().collect());
    }
}

fn move_to(app: &App, folder: PathBuf, title: String, files: Vec<ClipFile>) {
    let paths = files.iter().map(|file| file.path.clone()).collect();
    editor::change_files(app, paths, move || {
        let (moves, result) = clip_moves::to_folder(&files, &folder, &DraftStore::for_user());
        show_moves(moves.clone(), result, move |app, moves| {
            let text = counted("clips.moved_one", "clips.moved", moves.len(), &app.texts());
            app.toasts.moved(app, &text, &title, moves);
        });
        (moves, Ok(()))
    });
}

/// Takes back what a message at the bottom told.
pub fn undo(app: &App, moves: Vec<Move>) {
    let paths = moves.iter().map(|done| done.to.clone()).collect();
    editor::change_files(app, paths, move || {
        let (moves, result) = clip_moves::back(&moves, &DraftStore::for_user());
        show_moves(moves.clone(), result, |app, moves| {
            let text = counted(
                "clips.moved_back_one",
                "clips.moved_back",
                moves.len(),
                &app.texts(),
            );
            app.toasts.moved(app, &text, "", Vec::new());
        });
        (moves, Ok(()))
    });
}

/// Shows the new places, and what went wrong on the way.
fn show_moves(
    moves: Vec<Move>,
    result: Result<()>,
    tell: impl FnOnce(&App, Vec<Move>) + Send + 'static,
) {
    let problem = result.err().map(|error| format!("{error:#}"));
    in_window(move |app| {
        for Move { from, to } in &moves {
            app.clips.pictures().moved(from, to);
        }
        clips_page::follow_favourites(app, &moves);
        clip_selection::select_none(app);
        clips_page::refresh(app);
        match problem {
            Some(reason) => app.toasts.moved_partly(app, &reason, moves),
            None if moves.is_empty() => {}
            None => tell(app, moves),
        }
    });
}

/// Puts a folder without anything in it into the recycle bin.
fn delete_empty(app: &App) {
    let key = app.ui.global::<ClipMenuState>().get_game();
    if let Some(folder) = clips_page::with_game(app, &key, |game, _| game.folder.clone()) {
        run(folder, |folder| {
            // Something may have arrived since the menu was opened.
            if !clip_files::is_empty(folder) {
                bail!("{} is not empty", folder.display());
            }
            shell::recycle(folder)?;
            in_window(clips_page::refresh);
            Ok(())
        });
    }
}
