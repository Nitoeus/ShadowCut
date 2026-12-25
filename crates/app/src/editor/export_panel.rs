use std::path::PathBuf;

use shadowcut_config::{CUT, SOUND};
use shadowcut_editor::{
    ClipEdit, EditorError, ExportOptions, SoundFileOptions, SoundLayout, can_copy, can_fit,
};
use shadowcut_platform::{new_file, new_sound, set_sources};
use slint::ComponentHandle;

use super::session::Session;
use super::view::exact_clock;
use super::{in_session, with_session};
use crate::app::App;
use crate::clips_page;
use crate::export_choices::{self, HEIGHTS, RATES, useless};
use crate::export_job;
use crate::ui::ExportState;

pub fn connect(app: &App) {
    let state = app.ui.global::<ExportState>();
    state.on_open_options(|| with_session(open_options));
    state.on_start(|| with_session(start));
    state.on_cancel(|| {
        with_session(|app, session| {
            session.export = None;
            reset(app);
        });
    });
}

/// Hides everything about the export.
pub fn reset(app: &App) {
    let state = app.ui.global::<ExportState>();
    state.set_visible(false);
    state.set_options_visible(false);
    state.set_running(false);
}

fn open_options(app: &App, session: &mut Session) {
    session.stop(app);
    prepare(app, session);
    app.ui.global::<ExportState>().set_options_visible(true);
}

/// Tells the window what is possible with this clip.
fn prepare(app: &App, session: &Session) {
    let info = session.footage().info();
    let state = app.ui.global::<ExportState>();
    state.set_new_length(exact_clock(session.edit().length(), 1).into());
    state.set_can_copy(can_copy(session.edit()));
    state.set_possible_sizes(export_job::possible(session.edit().length()));
    state.set_useless_heights(useless(&HEIGHTS, info.size.1));
    state.set_useless_rates(useless(&RATES, info.fps));
}

fn start(app: &App, session: &mut Session) {
    session.stop(app);
    prepare(app, session);
    let state = app.ui.global::<ExportState>();
    if state.get_sound_only() {
        start_sounds(app, session);
        return;
    }
    let largest = export_job::largest(state.get_size_choice());
    if largest.is_some_and(|largest| !can_fit(session.edit().length(), largest)) {
        // The panel tells why.
        state.set_options_visible(true);
        return;
    }
    let folder = app.settings.borrow().output_folder.clone();
    let target = match new_file(&folder, CUT, Some(session.game())) {
        Ok(target) => target,
        Err(error) => {
            app.toasts
                .problem(app, "editor.export_failed", &error.to_string());
            return;
        }
    };
    let options = ExportOptions {
        // Chat programs only play the first track.
        sounds: if state.get_separate_sounds() && largest.is_none() {
            SoundLayout::Separate
        } else {
            SoundLayout::Mixed
        },
        mixed_name: app.texts().get("editor.all_sounds"),
        only_copy: state.get_only_copy() && !state.get_encodes(),
        largest,
        limits: export_choices::limits(&state),
    };
    show_progress(app);
    let id = session.id();
    session.export = Some(export_job::start(
        session.footage().clone(),
        session.edit().clone(),
        options,
        target,
        report_to(id),
        move |result, target, edit| {
            in_session(id, |app, session| {
                finish(app, session, result, target, edit);
            });
        },
    ));
}

/// Writes files with nothing but the sounds.
fn start_sounds(app: &App, session: &mut Session) {
    let state = app.ui.global::<ExportState>();
    let options = SoundFileOptions {
        format: export_choices::sound_format(&state),
        sounds: if state.get_separate_files() {
            SoundLayout::Separate
        } else {
            SoundLayout::Mixed
        },
    };
    let folder = app.settings.borrow().output_folder.clone();
    let extension = options.format.extension();
    let target = match new_sound(&folder, SOUND, Some(session.game()), extension) {
        Ok(target) => target,
        Err(error) => {
            app.toasts
                .problem(app, "export.sound_failed", &error.to_string());
            return;
        }
    };
    show_progress(app);
    let id = session.id();
    session.export = Some(export_job::start_sounds(
        session.footage().clone(),
        session.edit().clone(),
        options,
        target,
        report_to(id),
        move |result| in_session(id, |app, session| finish_sounds(app, session, result)),
    ));
}

fn finish_sounds(app: &App, session: &mut Session, result: Result<Vec<PathBuf>, EditorError>) {
    // The panel was already closed, or belongs to a newer export.
    if matches!(result, Err(EditorError::Cancelled)) {
        return;
    }
    session.export = None;
    reset(app);
    // The pictures are not in a file yet, so the draft stays.
    match result {
        Ok(files) => app.toasts.saved_sounds(app, files),
        Err(EditorError::Silent) => {
            let reason = app.texts().get("export.silent");
            app.toasts.problem(app, "export.sound_failed", &reason);
        }
        Err(error) => app
            .toasts
            .problem(app, "export.sound_failed", &error.to_string()),
    }
}

fn show_progress(app: &App) {
    let state = app.ui.global::<ExportState>();
    state.set_progress(0.0);
    state.set_running(true);
    state.set_options_visible(false);
    state.set_visible(true);
}

/// Shows the progress as long as the same clip is open.
fn report_to(id: u64) -> impl Fn(f32) + Send + 'static {
    move |progress| {
        in_session(id, move |app, _| {
            app.ui.global::<ExportState>().set_progress(progress);
        });
    }
}

fn finish(
    app: &App,
    session: &mut Session,
    result: Result<(), EditorError>,
    target: PathBuf,
    edit: ClipEdit,
) {
    // The panel was already closed, or belongs to a newer export.
    if matches!(result, Err(EditorError::Cancelled)) {
        return;
    }
    session.export = None;
    reset(app);
    match result {
        Ok(()) => {
            let footage = session.footage();
            let (sources, _) = footage.needed_for(&edit);
            // Sources can be deleted after cutting. Music must never be one.
            let sources: Vec<_> = sources
                .enumerate()
                .filter(|&(number, _)| !footage.is_music(number))
                .map(|(_, path)| path.to_owned())
                .collect();
            // Without them, only the hint about the originals is missing.
            let _ = set_sources(&target, &sources);
            session.mark_saved(app, edit);
            app.toasts.saved(app, "editor.exported", target);
            clips_page::refresh(app);
        }
        Err(error) => app
            .toasts
            .problem(app, "editor.export_failed", &error.to_string()),
    }
}
