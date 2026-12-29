//! Writes new clips one after another, while the user goes on with others.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};

use shadowcut_config::{CUT, SOUND};
use shadowcut_editor::{
    ClipEdit, EditorError, ExportOptions, Footage, Limits, Quality, RateControl, SoundFileOptions,
    SoundLayout, VideoCodec,
};
use shadowcut_platform::{new_file, new_sound, set_sources};
use slint::ComponentHandle;

use crate::app::{App, in_window, with_app};
use crate::clip_files::ClipFile;
use crate::clip_texts::counted;
use crate::clips_page;
use crate::editor;
use crate::export_job::{self, ExportJob};
use crate::ui::ExportQueue as State;

pub struct Task {
    pub title: String,
    pub game: String,
    pub work: Work,
}

pub enum Work {
    Video {
        footage: Footage,
        edit: ClipEdit,
        options: ExportOptions,
    },
    Sounds {
        footage: Footage,
        edit: ClipEdit,
        options: SoundFileOptions,
    },
    /// Writes a small copy of the whole clip.
    Shrink { clip: PathBuf },
}

impl Work {
    fn paths(&self) -> Vec<PathBuf> {
        match self {
            Self::Video { footage, .. } | Self::Sounds { footage, .. } => {
                footage.paths().map(Path::to_owned).collect()
            }
            Self::Shrink { clip } => vec![clip.clone()],
        }
    }
}

struct Running {
    /// Gone once it was stopped. Its last report still follows.
    job: Option<ExportJob>,
    paths: Vec<PathBuf>,
}

#[derive(Default)]
pub struct ExportQueue {
    waiting: RefCell<VecDeque<Task>>,
    running: RefCell<Option<Running>>,
    /// The window closes as soon as the last file was let go.
    is_closing: Cell<bool>,
}

pub fn connect(app: &App) {
    let state = app.ui.global::<State>();
    state.on_cancel(|| with_app(cancel));
    state.on_cancel_all(|| with_app(cancel_all));
    state.on_close_anyway(|| {
        with_app(|app| {
            app.exports.is_closing.set(true);
            cancel_all(app);
            start_next(app);
        });
    });
}

pub fn is_busy(app: &App) -> bool {
    app.exports.running.borrow().is_some()
}

/// Whether one of the files is still needed, so it must stay as it is.
pub fn uses_any(app: &App, paths: &[PathBuf]) -> bool {
    let needs = |used: &[PathBuf]| used.iter().any(|path| paths.contains(path));
    let running = app.exports.running.borrow();
    let waiting = app.exports.waiting.borrow();
    running
        .as_ref()
        .is_some_and(|running| needs(&running.paths))
        || waiting.iter().any(|task| needs(&task.work.paths()))
}

pub fn push(app: &App, task: Task) {
    app.exports.waiting.borrow_mut().push_back(task);
    start_next(app);
}

/// Writes a small copy of each clip. The clips themselves stay.
pub fn shrink(app: &App, files: &[ClipFile]) {
    for file in files {
        let title = clips_page::title_of(app, file);
        let task = Task {
            title: app.texts().with("clips.shrinking", "name", &title),
            game: file.game.clone(),
            work: Work::Shrink {
                clip: file.path.clone(),
            },
        };
        push(app, task);
    }
}

fn cancel(app: &App) {
    if let Some(running) = app.exports.running.borrow_mut().as_mut() {
        running.job = None;
    }
}

fn cancel_all(app: &App) {
    app.exports.waiting.borrow_mut().clear();
    cancel(app);
    show(app);
}

fn show(app: &App) {
    let state = app.ui.global::<State>();
    let waiting = app.exports.waiting.borrow().len();
    state.set_busy(is_busy(app));
    state.set_waiting(waiting as i32);
    let texts = app.texts();
    let text = counted("export.waiting_one", "export.waiting", waiting, &texts);
    state.set_waiting_text(text.into());
}

fn start_next(app: &App) {
    while !is_busy(app) {
        let Some(task) = app.exports.waiting.borrow_mut().pop_front() else {
            break;
        };
        let state = app.ui.global::<State>();
        state.set_title(task.title.as_str().into());
        state.set_progress(0.0);
        let paths = task.work.paths();
        match begin(app, task) {
            Ok(job) => {
                let job = Some(job);
                app.exports.running.replace(Some(Running { job, paths }));
            }
            Err(error) => app
                .toasts
                .problem(app, "editor.export_failed", &error.to_string()),
        }
    }
    show(app);
    if !is_busy(app) {
        app.ui.global::<State>().set_asks_to_close(false);
        if app.exports.is_closing.take() {
            // Fails only without a window, when there is nothing to hide.
            let _ = app.ui.hide();
        }
    }
}

fn begin(app: &App, task: Task) -> std::io::Result<ExportJob> {
    let folder = app.settings.borrow().output_folder.clone();
    let game = Some(task.game.as_str());
    Ok(match task.work {
        Work::Video {
            footage,
            edit,
            options,
        } => {
            let target = new_file(&folder, CUT, game)?;
            let used = footage.clone();
            let on_end = move |result: Result<(), EditorError>, target: PathBuf, edit: ClipEdit| {
                if result.is_ok() {
                    // Without them, only the hint about the originals is missing.
                    let _ = set_sources(&target, &sources(&used, &edit));
                }
                ended(move |app| match result {
                    Ok(()) => {
                        editor::exported(app, &used, edit);
                        saved(app, target);
                    }
                    Err(error) => failed(app, "editor.export_failed", &error),
                });
            };
            export_job::start(footage, edit, options, target, show_progress, on_end)
        }
        Work::Sounds {
            footage,
            edit,
            options,
        } => {
            let extension = options.format.extension();
            let target = new_sound(&folder, SOUND, game, extension)?;
            let on_end = |result: Result<Vec<PathBuf>, EditorError>| {
                // The pictures are not in a file yet, so the draft stays.
                ended(move |app| match result {
                    Ok(files) => app.toasts.saved_sounds(app, files),
                    Err(error) => failed(app, "export.sound_failed", &error),
                });
            };
            export_job::start_sounds(footage, edit, options, target, show_progress, on_end)
        }
        Work::Shrink { clip } => {
            let target = new_file(&folder, CUT, game)?;
            let options = small(app.texts().get("editor.all_sounds"));
            let original = clip.clone();
            let on_end = move |result: Result<(), EditorError>, target: PathBuf| {
                let is_smaller = size_of(&target) < size_of(&original);
                if result.is_ok() && is_smaller {
                    // Without it, only the hint about the original is missing.
                    let _ = set_sources(&target, &[original]);
                } else if result.is_ok() {
                    // Nobody needs the copy, and it is no problem if it stays.
                    let _ = std::fs::remove_file(&target);
                }
                ended(move |app| match result {
                    Ok(()) if is_smaller => saved(app, target),
                    Ok(()) => {
                        app.toasts
                            .info(app, "clips.already_small", "clips.already_small_hint");
                    }
                    Err(error) => failed(app, "editor.export_failed", &error),
                });
            };
            export_job::start_smaller(clip, options, target, show_progress, on_end)
        }
    })
}

/// The choices of the small preset.
fn small(mixed_name: String) -> ExportOptions {
    ExportOptions {
        sounds: SoundLayout::Mixed,
        mixed_name,
        only_copy: false,
        largest: None,
        limits: Limits {
            height: Some(1080),
            fps: Some(60),
        },
        quality: Quality {
            codec: Some(VideoCodec::Hevc),
            bitrate: Some(6_000_000),
            rate: RateControl::Variable,
        },
        sound_bitrate: 128_000,
    }
}

/// The clips that can be deleted after cutting. Music must never be one.
fn sources(footage: &Footage, edit: &ClipEdit) -> Vec<PathBuf> {
    let (paths, _) = footage.needed_for(edit);
    paths
        .enumerate()
        .filter(|&(number, _)| !footage.is_music(number))
        .map(|(_, path)| path.to_owned())
        .collect()
}

fn size_of(path: &Path) -> u64 {
    std::fs::metadata(path).map_or(0, |data| data.len())
}

fn show_progress(progress: f32) {
    in_window(move |app| app.ui.global::<State>().set_progress(progress));
}

/// Goes on with the next one after `tell` told about this one.
fn ended(tell: impl FnOnce(&App) + Send + 'static) {
    in_window(move |app| {
        app.exports.running.replace(None);
        tell(app);
        start_next(app);
    });
}

fn saved(app: &App, target: PathBuf) {
    app.toasts.saved(app, "editor.exported", target);
    clips_page::refresh(app);
}

fn failed(app: &App, title: &str, error: &EditorError) {
    match error {
        EditorError::Cancelled => {}
        EditorError::Silent => {
            let reason = app.texts().get("export.silent");
            app.toasts.problem(app, title, &reason);
        }
        error => app.toasts.problem(app, title, &error.to_string()),
    }
}
