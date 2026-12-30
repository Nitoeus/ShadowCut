//! The ways out of the window: its own button, and quitting the service as well.
//! Neither cuts off a new clip that is still written without asking.

use std::cell::Cell;

use shadowcut_protocol::Request;
use slint::{CloseRequestResponse, ComponentHandle};

use crate::app::{App, in_window, with_app};
use crate::editor;
use crate::export_queue;
use crate::ui::{ExportQueue, SettingsState};
use crate::viewer;

/// What the user has already decided.
#[derive(Default)]
pub struct Leaving {
    /// The window closes as soon as nothing is written anymore.
    is_due: Cell<bool>,
    /// The background service goes before it.
    quits_service: Cell<bool>,
}

#[derive(Debug, PartialEq, Eq)]
enum Step {
    /// The user may stop the exports.
    Ask,
    /// A cut in the viewer is short, so it is only waited for.
    Wait,
    QuitService,
    Close,
}

impl Leaving {
    fn quit_when_done(&self) {
        self.is_due.set(true);
        self.quits_service.set(true);
    }

    /// The service is only asked once. If it hangs, the window can still close.
    fn next_step(&self, is_exporting: bool, is_cutting: bool) -> Step {
        if is_exporting {
            Step::Ask
        } else if is_cutting {
            Step::Wait
        } else if self.quits_service.take() {
            Step::QuitService
        } else {
            Step::Close
        }
    }

    fn stay(&self) {
        self.is_due.set(false);
        self.quits_service.set(false);
    }
}

pub fn connect(app: &App) {
    app.ui.window().on_close_requested(|| {
        let mut response = CloseRequestResponse::HideWindow;
        with_app(|app| {
            if !may_close(app) {
                response = CloseRequestResponse::KeepWindowShown;
            }
        });
        response
    });
    let settings = app.ui.global::<SettingsState>();
    settings.on_quit_everything(|| with_app(quit_everything));
    app.ui
        .global::<ExportQueue>()
        .on_stay_open(|| with_app(stay));
}

/// Whether a new clip is not ready yet.
pub fn is_writing(app: &App) -> bool {
    export_queue::is_busy(app) || viewer::is_cutting(app)
}

/// The window closes once the exports that were just stopped have ended.
pub fn close_when_done(app: &App) {
    app.leaving.is_due.set(true);
}

/// The window stays open after all, because the user wants it or must see what
/// went wrong.
pub fn stay(app: &App) {
    app.leaving.stay();
    app.ui.global::<ExportQueue>().set_closes_when_done(false);
}

/// Leaves if that only waited for what has just ended.
pub fn go_on() {
    // Whoever calls this may still use what closing needs.
    in_window(|app| {
        if app.leaving.is_due.get() && !export_queue::is_busy(app) {
            leave(app);
        }
    });
}

fn quit_everything(app: &App) {
    app.leaving.quit_when_done();
    app.ui
        .global::<ExportQueue>()
        .set_closes_when_done(is_writing(app));
    leave(app);
}

fn leave(app: &App) {
    if may_close(app) {
        // Fails only without a window, when there is nothing to hide.
        let _ = app.ui.hide();
    }
}

/// Does what is next on the way out, and tells whether only closing is left.
fn may_close(app: &App) -> bool {
    editor::keep_draft(app);
    let step = app
        .leaving
        .next_step(export_queue::is_busy(app), viewer::is_cutting(app));
    match step {
        Step::Ask => app.ui.global::<ExportQueue>().set_asks_to_close(true),
        Step::Wait => {
            // It would end with the window, and leave half a file.
            let hint = if app.leaving.is_due.get() {
                "settings.quit_waits"
            } else {
                "viewer.still_cutting_hint"
            };
            app.toasts.info(app, "viewer.still_cutting", hint);
        }
        // The window also closes if no service answers.
        Step::QuitService => app.service.send(Request::Quit, |app, _| leave(app)),
        Step::Close => return true,
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closing_the_window_leaves_the_service_alone() {
        let leaving = Leaving::default();
        assert_eq!(leaving.next_step(true, false), Step::Ask);
        assert_eq!(leaving.next_step(false, true), Step::Wait);
        assert_eq!(leaving.next_step(false, false), Step::Close);
        assert!(!leaving.is_due.get());
    }

    #[test]
    fn quitting_waits_for_new_clips_and_then_ends_the_service() {
        let leaving = Leaving::default();
        leaving.quit_when_done();
        assert_eq!(leaving.next_step(true, true), Step::Ask);
        assert_eq!(leaving.next_step(false, true), Step::Wait);
        assert!(leaving.is_due.get());
        assert_eq!(leaving.next_step(false, false), Step::QuitService);
        assert_eq!(leaving.next_step(false, false), Step::Close);
    }

    #[test]
    fn the_wish_to_quit_can_be_taken_back() {
        let leaving = Leaving::default();
        leaving.quit_when_done();
        leaving.stay();
        assert!(!leaving.is_due.get());
        assert_eq!(leaving.next_step(false, false), Step::Close);
    }
}
