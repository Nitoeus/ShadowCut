use std::cell::RefCell;
use std::path::PathBuf;
use std::time::Duration;

use shadowcut_protocol::Notice;
use slint::{ComponentHandle, Timer, TimerMode};

use crate::app::{App, with_app};
use crate::clip_bin;
use crate::clip_files::is_video;
use crate::clip_folders;
use crate::clip_menu;
use crate::clip_moves::Move;
use crate::clips_page;
use crate::shell;
use crate::ui::{MainWindow, Toast};
use crate::viewer;

const SHORT: Duration = Duration::from_secs(5);
/// Problems come with an explanation that takes longer to read, and choosing
/// what to do next needs a moment.
const LONG: Duration = Duration::from_secs(12);

/// Short messages at the bottom of the window.
#[derive(Default)]
pub struct Toasts {
    timer: Timer,
    files: RefCell<Vec<PathBuf>>,
    undo: RefCell<Undo>,
}

/// What can still be taken back.
#[derive(Default)]
enum Undo {
    #[default]
    Nothing,
    Moves(Vec<Move>),
    /// What was deleted last.
    Deletion,
}

/// What a message says and offers.
#[derive(Default)]
struct Message<'a> {
    title: &'a str,
    detail: &'a str,
    is_problem: bool,
    files: Vec<PathBuf>,
    undo: Undo,
}

impl Toasts {
    pub fn connect(&self, ui: &MainWindow) {
        let toast = ui.global::<Toast>();
        toast.on_show_file(|| {
            with_app(|app| {
                if let Some(file) = app.toasts.files.borrow().first().cloned() {
                    clips_page::run(file, shell::show_in_folder);
                }
            });
        });
        toast.on_play(|| {
            with_app(|app| {
                let file = app.toasts.files.borrow().first().cloned();
                if let Some(file) = file {
                    viewer::open(app, file);
                }
            });
        });
        toast.on_copy(|| {
            with_app(|app| {
                let files = app.toasts.files.borrow().clone();
                if !files.is_empty() {
                    clip_menu::copy(files);
                }
            });
        });
        toast.on_undo(|| {
            with_app(|app| {
                app.ui.global::<Toast>().set_visible(false);
                match app.toasts.undo.take() {
                    Undo::Nothing => {}
                    Undo::Moves(moves) => clip_folders::undo(app, moves),
                    Undo::Deletion => clip_bin::undo(app),
                }
            });
        });
    }

    pub fn hide(&self, app: &App) {
        app.ui.global::<Toast>().set_visible(false);
    }

    /// Shows a message from the service.
    pub fn notice(&self, app: &App, notice: Notice) {
        let name = notice
            .file
            .as_deref()
            .and_then(|path| path.file_name())
            .map(|name| name.to_string_lossy().into_owned());
        let detail = notice.detail.or(name).unwrap_or_default();
        let is_problem = notice.kind.is_problem();
        self.show(
            app,
            Message {
                title: &app.texts().get(notice.kind.text_key()),
                detail: &detail,
                is_problem,
                files: notice.file.into_iter().collect(),
                ..Message::default()
            },
        );
    }
    /// Shows a translated title with the technical reason below.
    pub fn problem(&self, app: &App, title: &str, reason: &str) {
        self.show(
            app,
            Message {
                title: &app.texts().get(title),
                detail: reason,
                is_problem: true,
                ..Message::default()
            },
        );
    }

    /// Shows a translated title with a translated explanation.
    pub fn info(&self, app: &App, title: &str, explanation: &str) {
        self.show(
            app,
            Message {
                title: &app.texts().get(title),
                detail: &app.texts().get(explanation),
                ..Message::default()
            },
        );
    }

    /// Tells that a new file is ready.
    pub fn saved(&self, app: &App, title: &str, file: PathBuf) {
        let name = file.file_name().unwrap_or_default().to_owned();
        self.show(
            app,
            Message {
                title: &app.texts().get(title),
                detail: &name.to_string_lossy(),
                files: vec![file],
                ..Message::default()
            },
        );
    }

    /// Tells that one or more files with sound are ready.
    pub fn saved_sounds(&self, app: &App, files: Vec<PathBuf>) {
        let texts = app.texts();
        let title = match files.len() {
            1 => texts.get("export.sound_saved"),
            count => texts.with("export.sounds_saved", "count", &count.to_string()),
        };
        let names = files.iter().filter_map(|file| file.file_name());
        let names: Vec<_> = names.map(|name| name.to_string_lossy()).collect();
        let detail = names.join(", ");
        self.show(
            app,
            Message {
                title: &title,
                detail: &detail,
                files,
                ..Message::default()
            },
        );
    }

    /// Tells that clips have another place now, which can be taken back.
    pub fn moved(&self, app: &App, title: &str, folder: &str, moves: Vec<Move>) {
        self.show(
            app,
            Message {
                title,
                detail: folder,
                undo: Undo::Moves(moves),
                ..Message::default()
            },
        );
    }

    /// Tells that clips are in the recycle bin, and can come back.
    pub fn deleted(&self, app: &App, title: &str, hint: &str) {
        self.show(
            app,
            Message {
                title,
                detail: hint,
                undo: Undo::Deletion,
                ..Message::default()
            },
        );
    }

    /// Tells why not all clips could be moved.
    pub fn moved_partly(&self, app: &App, reason: &str, moves: Vec<Move>) {
        self.show(
            app,
            Message {
                title: &app.texts().get("clips.failed"),
                detail: reason,
                is_problem: true,
                undo: Undo::Moves(moves),
                ..Message::default()
            },
        );
    }

    fn show(&self, app: &App, message: Message) {
        let toast = app.ui.global::<Toast>();
        toast.set_title(message.title.into());
        toast.set_detail(message.detail.into());
        toast.set_is_problem(message.is_problem);
        toast.set_has_file(!message.files.is_empty());
        toast.set_is_video(message.files.first().is_some_and(|file| is_video(file)));
        let can_undo = match &message.undo {
            Undo::Nothing => false,
            Undo::Moves(moves) => !moves.is_empty(),
            Undo::Deletion => true,
        };
        toast.set_can_undo(can_undo);
        toast.set_visible(true);
        let offers = !message.files.is_empty() || can_undo;
        let duration = if message.is_problem || offers {
            LONG
        } else {
            SHORT
        };
        self.files.replace(message.files);
        self.undo.replace(message.undo);
        self.timer.start(TimerMode::SingleShot, duration, || {
            with_app(|app| app.ui.global::<Toast>().set_visible(false));
        });
    }
}
