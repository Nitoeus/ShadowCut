//! Plays a clip without sound on its card, while the mouse rests there.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::time::Duration;

use shadowcut_editor::{Footage, Player, Position};
use shadowcut_platform::release_unused_memory;
use slint::{ComponentHandle, Image, Rgb8Pixel, SharedPixelBuffer, Timer, TimerMode};

use crate::app::{App, in_window, with_app};
use crate::clips_page;
use crate::editor;
use crate::editor::player_link::{self, PlayerView};
use crate::ui::{LivePreview, LookState};
use crate::viewer;

/// Large enough for the cards, and much less work than whole pictures.
const LARGEST_PICTURE: (u32, u32) = (480, 270);
/// Someone who only left the mouse there should not pay for it.
const LONGEST: i64 = 30_000_000;
/// The mouse often goes on to the next card.
const CLEANUP_DELAY: Duration = Duration::from_secs(3);

#[derive(Default)]
pub struct LivePreviews {
    running: RefCell<Option<Running>>,
    /// Counts the clips that were asked for. Late results of others are dropped.
    asked: Cell<u64>,
    cleanup: Timer,
}

struct Running {
    id: u64,
    path: PathBuf,
    /// Only kept alive.
    _player: Player,
    /// How much of the clip is shown, in microseconds.
    length: i64,
    is_over: bool,
}

pub fn connect(app: &App) {
    let state = app.ui.global::<LivePreview>();
    state.on_start(|clip| with_app(|app| start(app, clip)));
    state.on_stop(|| with_app(stop));
}

fn start(app: &App, clip: i32) {
    stop(app);
    if !app.ui.global::<LookState>().get_live_previews() {
        return;
    }
    let Some(path) = clips_page::path_of(app, clip) else {
        return;
    };
    let id = app.live_previews.asked.get();
    std::thread::spawn(move || {
        // The picture of the card stays if the clip cannot be read. Playing it
        // tells the reason.
        if let Ok(footage) = Footage::read(std::slice::from_ref(&path)) {
            in_window(move |app| play(app, id, path, footage));
        }
    });
}

fn play(app: &App, id: u64, path: PathBuf, footage: Footage) {
    if app.live_previews.asked.get() != id {
        return;
    }
    let mut edit = footage.unchanged();
    // Without tracks, not even a silent sound output is opened.
    edit.tracks.clear();
    let length = footage.info().length.clamp(1, LONGEST);
    let area = (LARGEST_PICTURE.0 as f32, LARGEST_PICTURE.1 as f32);
    let size = editor::fit(footage.info().size, area, LARGEST_PICTURE);
    let player = player_link::start(footage, edit, size, move |report| {
        in_window(move |app| {
            let is_over = {
                let mut running = app.live_previews.running.borrow_mut();
                let Some(running) = running.as_mut().filter(|running| running.id == id) else {
                    return;
                };
                report(app, running);
                running.is_over
            };
            if is_over {
                stop(app);
            }
        });
    });
    player.play();
    app.live_previews.running.replace(Some(Running {
        id,
        path,
        _player: player,
        length,
        is_over: false,
    }));
}

/// Shows the picture of the card again.
pub fn stop(app: &App) {
    let previews = &app.live_previews;
    previews.asked.set(previews.asked.get() + 1);
    let state = app.ui.global::<LivePreview>();
    state.set_clip(-1);
    let running = previews.running.take();
    if running.is_none() {
        return;
    }
    drop(running);
    state.set_picture(Image::default());
    state.set_progress(0.0);
    previews
        .cleanup
        .start(TimerMode::SingleShot, CLEANUP_DELAY, || {
            with_app(|app| {
                let is_busy = viewer::is_open(app)
                    || editor::has_open_clip(app)
                    || app.live_previews.running.borrow().is_some();
                if !is_busy {
                    release_unused_memory();
                }
            });
        });
}

/// Finds the clip again after the list changed.
pub fn follow_list(app: &App) {
    let Some(path) = path(app) else {
        return;
    };
    let state = app.ui.global::<LivePreview>();
    match clips_page::place_of(app, &path) {
        Some(place) if state.get_clip() >= 0 => state.set_clip(place as i32),
        Some(_) => {}
        None => stop(app),
    }
}

/// Lets go of the file if it is one of these. Returns whether it was.
pub fn release(app: &App, paths: &[PathBuf]) -> bool {
    let is_used = path(app).is_some_and(|path| paths.contains(&path));
    // Another one may just be opened.
    stop(app);
    is_used
}

fn path(app: &App) -> Option<PathBuf> {
    let running = app.live_previews.running.borrow();
    running.as_ref().map(|running| running.path.clone())
}

fn place(app: &App, path: &Path) -> i32 {
    clips_page::place_of(app, path).map_or(-1, |place| place as i32)
}

impl PlayerView for Running {
    fn show_picture(&mut self, app: &App, picture: SharedPixelBuffer<Rgb8Pixel>) {
        let state = app.ui.global::<LivePreview>();
        state.set_picture(Image::from_rgb8(picture));
        if state.get_clip() < 0 {
            state.set_clip(place(app, &self.path));
        }
    }

    fn show_playback(&mut self, app: &App, position: Position) {
        self.is_over = position.time >= LONGEST;
        let progress = position.time as f64 / self.length as f64;
        app.ui
            .global::<LivePreview>()
            .set_progress(progress.min(1.0) as f32);
    }

    fn playback_ended(&mut self, _app: &App) {
        self.is_over = true;
    }

    fn player_failed(&mut self, _app: &App, _reason: &str) {
        self.is_over = true;
    }
}
