//! The page that only plays a clip, apart from the editor.

mod cut;
mod film;
mod hover;

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::time::Duration;

use shadowcut_editor::Footage;
use shadowcut_platform::{marks_of, release_unused_memory};
use slint::{ComponentHandle, Image, ModelRc, Timer, TimerMode};

use crate::app::{App, clock, in_window, with_app};
use crate::clip_menu;
use crate::clip_selection;
use crate::clips_page;
use crate::editor;
use crate::export_job::ExportJob;
use crate::shell;
use crate::ui::{AppState, Page, ViewerState};
pub use cut::is_running as is_cutting;
use film::Film;

/// Resizing arrives in many small steps.
const PAUSE: Duration = Duration::from_millis(150);
/// The last threads need a moment to finish after a clip was closed.
const CLEANUP_DELAY: Duration = Duration::from_secs(1);
#[derive(Default)]
pub struct Viewer {
    film: RefCell<Option<Film>>,
    /// The clip of the page, also while its file is not open.
    path: RefCell<Option<PathBuf>>,
    /// Counts the clips that were asked for. Late results of others are dropped.
    asked: Cell<u64>,
    /// The page to return to.
    came_from: Cell<Page>,
    /// Which clips to play once the list is up to date, the best one first.
    waiting: RefCell<Option<Vec<PathBuf>>>,
    cut: RefCell<Option<ExportJob>>,
    pause: Timer,
    cleanup: Timer,
}

pub fn connect(app: &App) {
    let state = app.ui.global::<ViewerState>();
    state.on_leave(|| with_app(leave));
    state.on_edit(|| with_app(edit));
    state.on_go(|forward| with_app(|app| go(app, forward)));
    state.on_copy(|| {
        with_app(|app| {
            if let Some(path) = path(app) {
                clip_menu::copy(vec![path]);
            }
        });
    });
    state.on_toggle_favourite(|| {
        with_app(|app| {
            if let Some(path) = path(app) {
                clips_page::toggle_favourites(app, &[path]);
            }
        });
    });
    state.on_show_in_folder(|| {
        with_app(|app| {
            if let Some(path) = path(app) {
                clips_page::run(path, shell::show_in_folder);
            }
        });
    });
    state.on_toggle_full_screen(|| {
        with_app(|app| {
            let is_full = app.ui.global::<ViewerState>().get_is_full_screen();
            set_full_screen(app, !is_full);
        });
    });
    state.on_toggle_play(|| with_film(|app, film| film.toggle_play(app)));
    state.on_jump(|seconds| {
        with_film(|app, film| film.jump(app, i64::from(seconds) * 1_000_000));
    });
    state.on_scrub(|at| with_film(|app, film| film.scrub(app, at)));
    state.on_scrub_done(|| with_film(|app, film| film.scrub_done(app)));
    state.on_go_to_mark(|index| with_film(|app, film| film.go_to_mark(app, index as usize)));
    state.on_point_at(|at| with_film(|app, film| hover::point_at(app, film, at)));
    state.on_speed_changed(|| {
        with_film(|app, film| {
            let speed = app.ui.global::<ViewerState>().get_speed();
            film.player.set_speed(speed);
        });
    });
    cut::connect(app);
    state.on_resized(|| {
        with_app(|app| {
            app.viewer.pause.start(TimerMode::SingleShot, PAUSE, || {
                with_film(|app, film| film.fit(app));
            });
        });
    });
}

pub fn is_open(app: &App) -> bool {
    app.viewer.path.borrow().is_some()
}

fn path(app: &App) -> Option<PathBuf> {
    app.viewer.path.borrow().clone()
}

/// Plays a clip from its start.
pub fn open(app: &App, path: PathBuf) {
    let page = app.ui.global::<AppState>();
    if !is_open(app) {
        app.viewer.came_from.set(page.get_page());
    }
    app.toasts.hide(app);
    editor::pause(app);
    clip_selection::select_none(app);
    put_down(app);
    app.viewer.cleanup.stop();
    app.viewer.path.replace(Some(path.clone()));
    page.set_page(Page::Viewer);
    show_place(app);

    let number = app.viewer.asked.get();
    std::thread::spawn(move || {
        let marks = marks_of(&path);
        let footage = Footage::read(&[path]);
        in_window(move |app| {
            if app.viewer.asked.get() != number {
                return;
            }
            match footage {
                Ok(footage) => {
                    let film = Film::open(app, number, footage, marks);
                    app.viewer.film.replace(Some(film));
                }
                Err(error) => {
                    leave(app);
                    app.toasts
                        .problem(app, "editor.open_failed", &error.to_string());
                }
            }
        });
    });
}

/// Lets go of the file, while the page stays as it is.
fn put_down(app: &App) {
    app.viewer.asked.set(app.viewer.asked.get() + 1);
    app.viewer.film.replace(None);
    let state = app.ui.global::<ViewerState>();
    state.set_is_playing(false);
    state.set_picture(Image::default());
    state.set_hover_picture(Image::default());
    state.set_is_trimming(false);
    state.set_marks(ModelRc::default());
    state.set_progress(0.0);
    state.set_time(clock(0).into());
    state.set_total(clock(0).into());
}

pub fn leave(app: &App) {
    put_down(app);
    app.viewer.path.replace(None);
    set_full_screen(app, false);
    let page = match app.viewer.came_from.get() {
        Page::Editor if !editor::has_open_clip(app) => Page::Clips,
        page => page,
    };
    app.ui.global::<AppState>().set_page(page);
    clips_page::refresh(app);
    app.viewer
        .cleanup
        .start(TimerMode::SingleShot, CLEANUP_DELAY, || {
            release_unused_memory();
        });
}

fn edit(app: &App) {
    let Some(path) = path(app) else {
        return;
    };
    leave(app);
    // Coming from there, the same clip is still open.
    if editor::has_open_clip(app) && editor::last_path(app).as_ref() == Some(&path) {
        return;
    }
    let file = clips_page::file_of(app, &path);
    if let Some(file) = file {
        clips_page::edit_file(app, &file);
    }
}

/// The editor uses it, too.
pub fn set_full_screen(app: &App, is_full: bool) {
    let state = app.ui.global::<ViewerState>();
    if state.get_is_full_screen() != is_full {
        state.set_is_full_screen(is_full);
        app.ui.window().set_fullscreen(is_full);
    }
}

/// Plays the clip next to the current one.
fn go(app: &App, forward: bool) {
    let clips = clips_page::listed_with(app, path(app).as_deref());
    let place = clips
        .iter()
        .position(|clip| Some(clip) == path(app).as_ref());
    let next = place.and_then(|place| {
        if forward {
            place.checked_add(1)
        } else {
            place.checked_sub(1)
        }
    });
    if let Some(next) = next.and_then(|next| clips.get(next)) {
        open(app, next.clone());
    }
}

/// Tells what is played, and what is before and after it. Called whenever the
/// clips changed.
pub fn show_place(app: &App) {
    let Some(path) = path(app) else {
        return;
    };
    let state = app.ui.global::<ViewerState>();
    let file = clips_page::file_of(app, &path);
    state.set_title(clips_page::title_of_path(app, &path).into());
    state.set_is_favourite(app.clips.favourites.contains(&path));
    let details = file.map(|file| clips_page::details_of(app, &file));
    state.set_details(details.unwrap_or_default().into());
    state.set_current(clips_page::place_of(app, &path).map_or(-1, |place| place as i32));

    let clips = clips_page::listed_with(app, Some(&path));
    let place = clips.iter().position(|clip| *clip == path);
    state.set_has_previous(place.is_some_and(|place| place > 0));
    state.set_has_next(place.is_some_and(|place| place + 1 < clips.len()));
    let position = place.map(|place| format!("{} / {}", place + 1, clips.len()));
    state.set_position(position.unwrap_or_default().into());
}

/// Lets go of the clip if it is one of these. Returns what can be played
/// afterwards, the best one first.
pub fn release(app: &App, paths: &[PathBuf]) -> Option<Vec<PathBuf>> {
    let path = path(app).filter(|path| paths.contains(path))?;
    let mut clips = clips_page::listed_with(app, Some(&path));
    let place = clips.iter().position(|clip| *clip == path).unwrap_or(0);
    let mut before = clips.drain(..place).collect::<Vec<_>>();
    before.reverse();
    put_down(app);
    let mut wanted = vec![path];
    wanted.extend(clips.into_iter().skip(1));
    wanted.extend(before);
    Some(wanted)
}

/// Remembers what [`open_waiting`] plays.
pub fn wait_for(app: &App, wanted: Vec<PathBuf>) {
    app.viewer.waiting.replace(Some(wanted));
}

/// Continues after files were changed.
pub fn open_waiting(app: &App) {
    let Some(wanted) = app.viewer.waiting.take() else {
        return;
    };
    // The user may have gone on in the meantime.
    if !is_open(app) || app.viewer.film.borrow().is_some() {
        return;
    }
    let found = wanted
        .into_iter()
        .find(|path| clips_page::place_of(app, path).is_some());
    match found {
        Some(path) => open(app, path),
        None => leave(app),
    }
}

pub fn set_gain(app: &App, gain: f32) {
    if let Some(film) = app.viewer.film.borrow().as_ref() {
        film.player.set_volume(gain);
    }
}

/// Runs `action` with the clip that is played.
fn with_film(action: impl FnOnce(&App, &mut Film)) {
    with_app(|app| {
        if let Some(film) = app.viewer.film.borrow_mut().as_mut() {
            action(app, film);
        }
    });
}

/// The same for other threads. Does nothing if another clip is played now.
fn in_film(id: u64, action: impl FnOnce(&App, &mut Film) + Send + 'static) {
    in_window(move |app| {
        if let Some(film) = app.viewer.film.borrow_mut().as_mut()
            && film.id == id
        {
            action(app, film);
        }
    });
}
