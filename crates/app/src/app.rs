use std::cell::{Cell, OnceCell, RefCell};
use std::rc::{Rc, Weak};
use std::time::Duration;

use anyhow::Result;
use shadowcut_config::{MicrophoneDevice, Settings, SettingsStore};
use shadowcut_i18n::{Language, Texts};
use shadowcut_platform::app_name;
use shadowcut_protocol::{DisplayInfo, NoticeKind, Request, Response, Status};
use slint::ComponentHandle;

use crate::accent::GameColors;
use crate::app_colors::LearnedColors;
use crate::clip_bin::Deletions;
use crate::clip_drag;
use crate::clip_folders;
use crate::clip_menu;
use crate::clip_selection;
use crate::clips_page::{self, ClipsPage};
use crate::editor::{self, EditorPage};
use crate::export_choices;
use crate::export_queue::{self, ExportQueue};
use crate::folder_selection;
use crate::leaving::{self, Leaving};
use crate::live_preview::{self, LivePreviews};
use crate::look;
use crate::microphones;
use crate::monitors;
use crate::preview_sound::{self, PreviewSoundStore};
use crate::recording;
use crate::service::{self, ServiceLink};
use crate::settings_page;
use crate::title_bar;
use crate::toast::Toasts;
use crate::ui::{AppState, Connection, MainWindow, Page, Texts as UiTexts};
use crate::update::{self, Update};
use crate::viewer::{self, Viewer};
use crate::window_place;

const STATUS_INTERVAL: Duration = Duration::from_millis(400);

thread_local! {
    static APP: OnceCell<Weak<App>> = const { OnceCell::new() };
}

/// Everything behind the window. Lives on the thread of the window.
pub struct App {
    pub ui: MainWindow,
    pub service: ServiceLink,
    pub settings: RefCell<Settings>,
    pub displays: RefCell<Vec<DisplayInfo>>,
    /// The connected ones, once the service has listed them.
    pub microphones: RefCell<Option<Vec<MicrophoneDevice>>>,
    pub clips: ClipsPage,
    pub editor: EditorPage,
    pub viewer: Viewer,
    pub live_previews: LivePreviews,
    pub exports: ExportQueue,
    pub leaving: Leaving,
    pub deletions: Deletions,
    pub game_colors: GameColors,
    pub preview_sound: PreviewSoundStore,
    pub toasts: Toasts,
    pub colors: LearnedColors,
    pub update: Update,
    texts: RefCell<Rc<Texts>>,
    last_notice: Cell<u64>,
}

/// Runs `action` if the window is still open.
pub fn with_app(action: impl FnOnce(&App)) {
    let app = APP.with(|app| app.get().and_then(Weak::upgrade));
    if let Some(app) = app {
        action(&app);
    }
}

/// Like [`with_app`], for other threads.
pub fn in_window(action: impl FnOnce(&App) + Send + 'static) {
    // Fails only after the window was closed, when nothing is left to update.
    let _ = slint::invoke_from_event_loop(move || with_app(action));
}

/// Shows the window and returns once it is closed.
pub fn run() -> Result<()> {
    // The service uses the same file and reports problems with it.
    let settings = SettingsStore::for_user().load().unwrap_or_default();
    let app = Rc::new(App {
        ui: MainWindow::new()?,
        service: ServiceLink::start(),
        texts: RefCell::new(Rc::new(texts_for(&settings))),
        settings: RefCell::new(settings),
        displays: RefCell::default(),
        microphones: RefCell::default(),
        clips: ClipsPage::default(),
        editor: EditorPage::default(),
        viewer: Viewer::default(),
        live_previews: LivePreviews::default(),
        exports: ExportQueue::default(),
        leaving: Leaving::default(),
        deletions: Deletions::default(),
        game_colors: GameColors::default(),
        preview_sound: PreviewSoundStore::default(),
        toasts: Toasts::default(),
        colors: LearnedColors::for_user(),
        update: Update::default(),
        last_notice: Cell::new(0),
    });
    APP.with(|cell| cell.set(Rc::downgrade(&app)))
        .expect("the window is only opened once");

    app.ui.set_name(app_name().into());
    app.connect_callbacks();
    recording::connect(&app);
    title_bar::connect(&app);
    settings_page::connect(&app);
    clips_page::connect(&app);
    clip_menu::connect(&app);
    clip_folders::connect(&app);
    clip_selection::connect(&app);
    folder_selection::connect(&app);
    clip_drag::connect(&app);
    editor::connect(&app);
    viewer::connect(&app);
    look::connect(&app);
    export_choices::connect(&app);
    export_queue::connect(&app);
    leaving::connect(&app);
    live_preview::connect(&app);
    preview_sound::connect(&app);
    update::connect(&app);
    app.toasts.connect(&app.ui);
    settings_page::show(&app);
    watch_service();
    let place = window_place::prepare(app.ui.window());
    // The window exists as soon as the event loop runs.
    in_window(move |app| {
        title_bar::join(app, place);
        clips_page::refresh(app);
    });
    app.ui.run()?;
    Ok(())
}

fn texts_for(settings: &Settings) -> Texts {
    Texts::new(Language::choose(settings.language.as_deref()))
}

/// Starts the service if necessary, and then follows its status.
fn watch_service() {
    std::thread::spawn(|| {
        // The status below tells the user if this did not work.
        let _ = service::start();
        loop {
            let status = match service::ask(&Request::Status) {
                Ok(Response::Status(status)) => Some(status),
                _ => None,
            };
            in_window(|app| app.show_status(status));
            std::thread::sleep(STATUS_INTERVAL);
        }
    });
}

impl App {
    pub fn texts(&self) -> Rc<Texts> {
        Rc::clone(&self.texts.borrow())
    }

    /// Follows the language of the settings.
    pub fn update_language(&self) {
        let texts = texts_for(&self.settings.borrow());
        if texts.language() == self.texts().language() {
            return;
        }
        self.texts.replace(Rc::new(texts));
        let state = self.ui.global::<UiTexts>();
        state.set_version(state.get_version() + 1);
    }

    fn connect_callbacks(&self) {
        let texts = self.ui.global::<UiTexts>();
        texts.on_lookup(|key, _| {
            let mut text = String::new();
            with_app(|app| text = app.texts().get(&key));
            text.into()
        });
        texts.on_fill(|key, name, value, _| {
            let mut text = String::new();
            with_app(|app| text = app.texts().with(&key, &name, &value));
            text.into()
        });
        texts.set_version(1);

        let state = self.ui.global::<AppState>();
        state.on_page_opened(|page| {
            if page == Page::Editor {
                with_app(|app| {
                    if !editor::has_open_clip(app) {
                        clips_page::edit_latest(app);
                    }
                });
            }
            if page == Page::Settings {
                with_app(monitors::find);
                with_app(microphones::find);
            } else {
                with_app(clips_page::refresh);
            }
            if page == Page::Record {
                with_app(settings_page::learn_colors);
            }
        });
        state.on_toggle_recording(|| with_app(App::toggle_recording));
        // The service reports success and failure as a notice.
        state.on_save_replay(|| with_app(|app| app.service.send(Request::SaveReplay, |_, _| {})));
        state.on_connect_again(|| with_app(App::connect_again));
    }

    fn toggle_recording(&self) {
        let request = if self.ui.global::<AppState>().get_recording() {
            Request::StopRecording
        } else {
            Request::StartRecording
        };
        // The service reports success and failure as a notice.
        self.service.send(request, |_, _| {});
    }

    fn connect_again(&self) {
        self.ui
            .global::<AppState>()
            .set_connection(Connection::Connecting);
        std::thread::spawn(|| {
            if let Err(failure) = service::start() {
                in_window(move |app| app.toasts.problem(app, "record.offline", failure.reason()));
            }
        });
    }

    fn show_status(&self, status: Option<Status>) {
        let state = self.ui.global::<AppState>();
        let was_online = state.get_connection() == Connection::Online;
        let Some(status) = status else {
            state.set_connection(Connection::Offline);
            state.set_recording(false);
            state.set_replay_running(false);
            return;
        };
        state.set_connection(Connection::Online);
        recording::show(self, &status);
        state.set_replay_running(status.replay_running);
        state.set_microphone_open(status.microphone_open);

        let newest = status.notice.as_ref().map_or(0, |notice| notice.id);
        if !was_online {
            // Older notices were already shown next to the clock.
            self.last_notice.set(newest);
            settings_page::load(self);
            return;
        }
        if newest > self.last_notice.replace(newest)
            && let Some(notice) = status.notice
            && notice.kind != NoticeKind::RecordingStarted
        {
            // A recording may end with a problem and still leave a file.
            let has_file = !notice.kind.is_problem() || notice.file.is_some();
            if has_file && notice.kind != NoticeKind::MomentMarked {
                clips_page::refresh(self);
            }
            self.toasts.notice(self, notice);
        }
    }
}

/// Formats a length of time like a clock, such as `1:02:03` or `2:03`.
pub fn clock(seconds: u64) -> String {
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::clock;

    #[test]
    fn formats_lengths_like_a_clock() {
        assert_eq!(clock(5), "0:05");
        assert_eq!(clock(125), "2:05");
        assert_eq!(clock(3723), "1:02:03");
    }
}
