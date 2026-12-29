//! The page that cuts one clip.

mod add_clip;
mod export_panel;
mod file_marks;
mod files;
pub mod loading;
mod marks;
mod peek;
mod picture_settings;
mod pieces;
pub mod player_link;
mod pointer;
mod preview_touch;
mod project;
mod selection;
mod session;
mod settings;
mod tiles;
mod timeline;
pub mod view;
mod zooms;

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::time::Duration;

use shadowcut_editor::{ClipEdit, Footage, SavedEdit};
use shadowcut_platform::release_unused_memory;
use slint::{CloseRequestResponse, ComponentHandle, Timer, TimerMode};

use crate::app::{App, in_window, with_app};
use crate::clip_bin;
use crate::clip_selection;
use crate::clips_page;
use crate::drafts::DraftStore;
use crate::export_queue;
use crate::ui::{AppState, EditorState, ExportQueue, Page};
use crate::viewer;
pub use add_clip::add_chosen;
pub use file_marks::show as show_marks;
pub use files::{
    change_files, clip_loaded as clip_picture_loaded, folder_loaded as folder_picture_loaded,
    open_waiting, show as show_files,
};
use project::{DraftState, Project};
use session::Session;
pub use session::fit;

/// Tells how large the next file will be with the current choices.
pub fn show_export_size() {
    with_session(export_panel::show_size);
}

/// The last threads need a moment to finish after a clip was closed.
const CLEANUP_DELAY: Duration = Duration::from_secs(1);

/// The clip that is being cut, if there is one.
#[derive(Default)]
pub struct EditorPage {
    session: RefCell<Option<Session>>,
    last_path: RefCell<Option<PathBuf>>,
    /// Counts the opened clips, so late results of an older one are dropped.
    opened: Cell<u64>,
    /// Counts the clips that were asked for, so only the last one is shown.
    asked: Cell<u64>,
    /// A clip that is being opened, and those that continue it.
    following: RefCell<Option<(PathBuf, Vec<PathBuf>)>>,
    files: files::Files,
    cleanup: Timer,
}

pub fn has_open_clip(app: &App) -> bool {
    app.editor.session.borrow().is_some()
}

pub fn last_path(app: &App) -> Option<PathBuf> {
    app.editor.last_path.borrow().clone()
}

pub fn connect(app: &App) {
    let state = app.ui.global::<EditorState>();
    state.on_leave(|| with_app(close));
    state.on_resized(|| with_session(|app, session| session.resized(app)));

    state.on_toggle_play(|| with_session(|app, session| session.toggle_play(app)));
    state.on_step(|forward, is_long| {
        with_session(|app, session| session.step(app, forward, is_long));
    });
    state.on_jump(|seconds| with_session(|app, session| session.jump(app, seconds)));
    state.on_toggle_loop(|| with_session(|app, session| session.toggle_loop(app)));
    state.on_go_to_edge(|is_end| with_session(|app, session| session.go_to_edge(app, is_end)));
    state.on_scrub(|at| with_session(|app, session| session.scrub(app, at)));

    state.on_scrub_done(|| with_session(|app, session| session.scrub_done(app)));
    state.on_go_to_mark(|index| {
        with_session(|app, session| session.go_to_mark(app, index as usize));
    });

    state.on_press(|row, y, at, adds, draws| {
        with_session(|app, session| {
            clip_bin::edited(app);
            session.press(app, row, y, at, (adds, draws));
        });
    });
    state.on_press_right(|row, y, at| {
        with_session(|app, session| session.press_right(app, row, y, at));
    });
    state.on_hover(|row, y, at| with_session(|app, session| session.hover(app, row, y, at)));
    state.on_drag(|row, at| with_session(|app, session| session.drag(app, row, at)));
    state.on_release(|| with_session(|app, session| session.release(app)));
    state.on_select_all(|| with_session(|app, session| session.select_all(app)));
    state.on_clear_selection(|| {
        with_session(|app, session| session.select(app, Vec::new()));
    });

    state.on_delete_selection(|| with_session(|app, session| session.delete_selection(app)));
    state.on_delete_side(|is_right| {
        with_session(|app, session| session.delete_side(app, is_right));
    });
    state.on_keep_selection(|| with_session(|app, session| session.keep_selection(app)));
    state.on_copy(|| with_session(|app, session| session.copy(app)));
    state.on_paste(|| with_session(|app, session| session.paste(app)));
    state.on_duplicate(|| with_session(|app, session| session.duplicate(app)));
    state.on_toggle_silence(|| with_session(|app, session| session.toggle_silence(app)));
    state.on_toggle_fade(|is_end| {
        with_session(|app, session| session.toggle_fade(app, is_end));
    });
    state.on_set_piece_volume(|volume| {
        with_session(|app, session| session.set_piece_volume(app, volume));
    });
    state.on_toggle_link(|| with_session(|app, session| session.toggle_link(app)));
    state.on_toggle_magnet(|| with_session(|app, session| session.toggle_magnet(app)));
    state.on_go_to_cut(|forward| with_session(|app, session| session.go_to_cut(app, forward)));

    state.on_trim_here(|is_end| with_session(|app, session| session.trim_here(app, is_end)));
    state.on_gesture_done(|| with_session(|_, session| session.gesture_done()));
    state.on_split_here(|| with_session(|app, session| session.split_here(app)));
    state.on_move_sound(|from, to| {
        with_session(|app, session| session.move_sound(app, from, to));
    });
    state.on_toggle_solo(|sound| with_session(|app, session| session.toggle_solo(app, sound)));
    state.on_mute(|sound| with_session(|app, session| session.mute(app, sound)));
    state.on_set_volume(|sound, volume| {
        with_session(|app, session| session.set_volume(app, sound, volume));
    });
    state.on_add_zoom(|| with_session(|app, session| session.add_zoom(app)));
    state.on_select_zoom(|index| {
        with_session(|app, session| session.select_zoom(app, index));
    });
    state.on_drag_zoom(|index, grab, at| {
        with_session(|app, session| session.drag_zoom(app, index, grab, at));
    });
    state.on_drop_zoom(|| with_session(|app, session| session.drop_zoom(app)));
    state.on_set_zoom(|factor| with_session(|app, session| session.set_zoom(app, factor)));
    state.on_save_picture(|| with_session(|app, session| session.save_picture(app)));
    state.on_undo(|| with_session(|app, session| session.undo(app)));
    state.on_redo(|| with_session(|app, session| session.redo(app)));

    state.on_zoom(|factor, at| with_session(|app, session| session.zoom(app, factor, at)));
    state.on_set_scale(|scale| with_session(|app, session| session.set_scale(app, scale)));
    state.on_fit(|| with_session(|app, session| session.fit(app)));
    state.on_scroll(|distance| with_session(|app, session| session.scroll(app, distance)));

    preview_touch::connect(app);
    settings::connect(app);
    export_panel::connect(app);
    add_clip::connect(app);
    files::connect(app);
    file_marks::connect(app);
    peek::connect(app);
    app.ui.window().on_close_requested(|| {
        let mut response = CloseRequestResponse::HideWindow;
        with_session(|app, session| session.keep_draft(app));
        with_app(|app| {
            if export_queue::is_busy(app) {
                app.ui.global::<ExportQueue>().set_asks_to_close(true);
                response = CloseRequestResponse::KeepWindowShown;
            } else if viewer::is_cutting(app) {
                // It would end with the window, and leave half a file.
                app.toasts
                    .info(app, "viewer.still_cutting", "viewer.still_cutting_hint");
                response = CloseRequestResponse::KeepWindowShown;
            }
        });
        response
    });
}

/// Opens a clip or its draft once the description was read.
pub fn open(app: &App, path: PathBuf, title: String, game: String) {
    app.editor.following.take();
    if let Some(session) = app.editor.session.borrow_mut().as_mut() {
        session.stop(app);
        // It may be the same clip, which then continues with this draft.
        session.keep_draft(app);
    }
    let number = ask(app);
    let is_return = app.editor.files.is_return.take();
    std::thread::spawn(move || {
        let project = Project::open(path.clone(), game);
        in_window(move |app| {
            if app.editor.asked.get() != number {
                return;
            }
            match project {
                Ok(project) => show(app, path, title, project, is_return),
                Err(error) => {
                    let had_clip = app.ui.global::<EditorState>().get_has_clip();
                    if had_clip && !has_open_clip(app) {
                        close(app);
                    }
                    app.toasts
                        .problem(app, "editor.open_failed", &error.to_string());
                }
            }
        });
    });
}

/// The number for a clip that was asked for. Older ones are not shown anymore.
fn ask(app: &App) -> u64 {
    let number = app.editor.asked.get() + 1;
    app.editor.asked.set(number);
    number
}

fn show(app: &App, path: PathBuf, title: String, project: Project, is_return: bool) {
    app.editor.cleanup.stop();
    app.editor.last_path.replace(Some(path.clone()));
    // Lets go of the clip before, and of everything that was asked about it.
    app.editor.session.replace(None);
    export_panel::reset(app);
    add_clip::reset(app);
    clip_selection::select_none(app);
    // The page must exist first, because the pictures depend on its size.
    let state = app.ui.global::<EditorState>();
    state.set_has_clip(true);
    go_to(app, Page::Editor);
    state.set_title(title.into());
    match project.draft {
        DraftState::None => {}
        DraftState::Stored if is_return => {}
        DraftState::Stored => app
            .toasts
            .info(app, "editor.draft_opened", "editor.draft_hint"),
        DraftState::Unusable => {
            app.toasts.problem(
                app,
                "editor.draft_lost",
                &app.texts().get("editor.draft_lost_hint"),
            );
        }
    }
    let missing = project.footage.missing();
    if !missing.is_empty() {
        app.toasts
            .problem(app, "editor.music_missing", &missing.join(", "));
    }
    let session = Session::open(app, project);
    add_clip::add_following(app, &session, &path);
    app.editor.session.replace(Some(session));
    files::show(app);
}

/// The viewer stays in front, and returns to the right page by itself.
fn go_to(app: &App, page: Page) {
    if !viewer::is_open(app) {
        app.ui.global::<AppState>().set_page(page);
    }
}

/// Files from other programs continue the open clip, or become its music.
pub fn files_dropped(app: &App, files: Vec<PathBuf>) {
    let is_shown = app.ui.global::<AppState>().get_page() == Page::Editor && !viewer::is_open(app);
    match app.editor.session.borrow().as_ref() {
        Some(session) if is_shown => {
            add_clip::add_dropped(app, session, files);
        }
        _ => app
            .toasts
            .info(app, "editor.drop_nowhere", "editor.drop_nowhere_hint"),
    }
}

/// Stops playing, if a clip is open.
pub fn pause(app: &App) {
    if let Some(session) = app.editor.session.borrow_mut().as_mut() {
        session.stop(app);
    }
}

/// Makes the preview louder or quieter.
pub fn set_gain(app: &App, gain: f32) {
    if let Some(session) = app.editor.session.borrow().as_ref() {
        session.player.set_volume(gain);
    }
}

/// The number for a session that is about to be opened.
fn next_id(app: &App) -> u64 {
    let id = app.editor.opened.get() + 1;
    app.editor.opened.set(id);
    id
}

/// Shows new colors of apps, if a clip is open.
pub fn update_colors(app: &App) {
    if let Some(session) = app.editor.session.borrow_mut().as_mut() {
        session.update_colors(app);
    }
}

/// Runs `action` with the open clip.
fn with_session(action: impl FnOnce(&App, &mut Session)) {
    with_app(|app| {
        if let Some(session) = app.editor.session.borrow_mut().as_mut() {
            action(app, session);
        }
    });
}

/// Like [`with_session`], for other threads. Does nothing if another clip was
/// opened in the meantime.
fn in_session(id: u64, action: impl FnOnce(&App, &mut Session) + Send + 'static) {
    in_window(move |app| {
        if let Some(session) = app.editor.session.borrow_mut().as_mut()
            && session.id() == id
        {
            action(app, session);
        }
    });
}

/// Everything in `edit` is in a file of its own now, so it needs no draft.
pub fn exported(app: &App, footage: &Footage, edit: ClipEdit) {
    let first = footage.first_path();
    if let Some(session) = app.editor.session.borrow_mut().as_mut()
        && session.footage().first_path() == first
    {
        session.mark_saved(app, edit);
        return;
    }
    // Another clip is open by now.
    let store = DraftStore::for_user();
    let (_, edit) = footage.needed_for(&edit);
    let draft = store.load(first);
    if draft.is_some_and(|draft| matches!(draft.edit, SavedEdit::Current(saved) if saved == edit)) {
        store.remove(first);
    }
}

/// Lets go of the clip, while the page stays as it is.
fn put_down(app: &App) {
    ask(app);
    if let Some(session) = app.editor.session.borrow_mut().as_mut() {
        session.stop(app);
        session.keep_draft(app);
    }
    // Stops the player.
    app.editor.session.replace(None);
}

fn close(app: &App) {
    put_down(app);
    let state = app.ui.global::<EditorState>();
    state.set_has_clip(false);
    state.set_picture(slint::Image::default());
    export_panel::reset(app);
    add_clip::reset(app);
    go_to(app, Page::Clips);
    clips_page::refresh(app);
    app.editor
        .cleanup
        .start(TimerMode::SingleShot, CLEANUP_DELAY, || {
            release_unused_memory();
        });
}
