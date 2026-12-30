//! Saves a part of the clip as a new one, without the editor.

use std::path::PathBuf;

use shadowcut_config::CUT;
use shadowcut_editor::{EditorError, ExportOptions, Limits, Quality, SoundLayout};
use shadowcut_platform::{new_file, set_sources};
use slint::ComponentHandle;

use super::{path, with_film};
use crate::app::{App, in_window, with_app};
use crate::clips_page;
use crate::export_choices;
use crate::export_job;
use crate::export_queue;
use crate::leaving;
use crate::ui::ViewerState;

pub fn connect(app: &App) {
    let state = app.ui.global::<ViewerState>();
    state.on_start_trim(|| with_film(|app, film| film.set_trimming(app, true)));
    state.on_end_trim(|| {
        with_app(cancel);
        with_film(|app, film| film.set_trimming(app, false));
    });
    state.on_trim(|is_end, at| with_film(|app, film| film.trim(app, is_end, at)));
    state.on_trim_here(|is_end| with_film(|app, film| film.trim_here(app, is_end)));
    state.on_cut(|| with_app(start));
}

/// It goes on when another clip is played or the page is left.
pub fn is_running(app: &App) -> bool {
    app.viewer.cut.borrow().is_some()
}

fn cancel(app: &App) {
    app.viewer.cut.replace(None);
    app.ui.global::<ViewerState>().set_is_cutting(false);
}

fn start(app: &App) {
    if is_running(app) {
        return;
    }
    let film = app.viewer.film.borrow();
    let Some((film, kept)) = film.as_ref().and_then(|film| Some((film, film.kept()?))) else {
        return;
    };
    let source = path(app);
    let file = source
        .as_ref()
        .and_then(|path| clips_page::file_of(app, path));
    let folder = app.settings.borrow().output_folder.clone();
    let game = file.as_ref().map(|file| file.game.as_str());
    let target = match new_file(&folder, CUT, game) {
        Ok(target) => target,
        Err(error) => {
            app.toasts
                .problem(app, "editor.export_failed", &error.to_string());
            return;
        }
    };
    let mut edit = film.footage.unchanged();
    edit.keep_between(kept);
    let state = app.ui.global::<ViewerState>();
    let options = ExportOptions {
        sounds: SoundLayout::Mixed,
        mixed_name: app.texts().get("editor.all_sounds"),
        only_copy: state.get_is_lossless(),
        largest: export_job::largest(state.get_size_choice()),
        limits: Limits {
            height: None,
            fps: export_choices::rate(state.get_fps_choice()),
        },
        quality: Quality::default(),
        sound_bitrate: ExportOptions::SOUND_BITRATE,
    };
    state.set_cut_progress(0.0);
    state.set_is_cutting(true);
    let job = export_job::start(
        film.footage.clone(),
        edit,
        options,
        target,
        |progress| {
            in_window(move |app| {
                app.ui.global::<ViewerState>().set_cut_progress(progress);
            });
        },
        move |result, target, _| {
            if result.is_ok() {
                // Without it, only the hint about the original is missing.
                let _ = set_sources(&target, &Vec::from_iter(source));
            }
            in_window(move |app| finish(app, result, target));
        },
    );
    app.viewer.cut.replace(Some(job));
}

fn finish(app: &App, result: Result<(), EditorError>, target: PathBuf) {
    leaving::go_on();
    // Another one may already be running.
    if matches!(result, Err(EditorError::Cancelled)) {
        return;
    }
    cancel(app);
    match result {
        Ok(()) => {
            if let Some(film) = app.viewer.film.borrow_mut().as_mut() {
                film.set_trimming(app, false);
            }
            app.toasts.saved(app, "editor.exported", target);
            clips_page::refresh(app);
        }
        Err(error) => export_queue::failed(app, "editor.export_failed", &error),
    }
}
