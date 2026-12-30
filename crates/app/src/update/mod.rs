//! Newer versions: looks for one on GitHub when the window opens and once a day.
//! Downloads nothing before the user asks for it.

mod release;
mod version;

use std::cell::Cell;
use std::process::Command;
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow};
use shadowcut_protocol::{Request, Response};
use slint::ComponentHandle;

use self::version::Version;
use crate::app::{App, in_window, with_app};
use crate::leaving;
use crate::service;
use crate::shell;
use crate::ui::{AppState, UpdateStage, UpdateState};

/// Opening the window is more important.
const FIRST_LOOK: Duration = Duration::from_secs(5);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);
const AFTER_FAILURE: Duration = Duration::from_secs(10 * 60);
const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);

/// The newer version, once one is known.
#[derive(Default)]
pub struct Update(Cell<Option<Version>>);

pub fn connect(app: &App) {
    let state = app.ui.global::<UpdateState>();
    state.set_installs(is_installed());
    state.on_check(|| {
        std::thread::spawn(look);
    });
    state.on_install(|| with_app(install));
    std::thread::spawn(|| {
        release::clean_up();
        std::thread::sleep(FIRST_LOOK);
        loop {
            std::thread::sleep(if look() { DAY } else { AFTER_FAILURE });
        }
    });
}

/// Asks GitHub, and returns whether it answered.
fn look() -> bool {
    in_window(|app| {
        let state = app.ui.global::<UpdateState>();
        if state.get_stage() != UpdateStage::Downloading {
            state.set_stage(UpdateStage::Checking);
        }
    });
    let answer = release::newest();
    let has_answer = answer.is_ok();
    in_window(move |app| {
        let state = app.ui.global::<UpdateState>();
        if state.get_stage() == UpdateStage::Downloading {
            return;
        }
        state.set_stage(match answer {
            Ok(Some(version)) if version > Version::current() => {
                app.update.0.set(Some(version));
                state.set_version(version.to_string().into());
                UpdateStage::Available
            }
            Ok(_) => UpdateStage::Latest,
            Err(_) => UpdateStage::CheckFailed,
        });
    });
    has_answer
}

/// Only the installer can replace the program. A copy without it is replaced by
/// the user.
fn is_installed() -> bool {
    std::env::current_exe().is_ok_and(|program| program.with_file_name("unins000.exe").exists())
}

fn install(app: &App) {
    let Some(version) = app.update.0.get() else {
        return;
    };
    if !is_installed() {
        std::thread::spawn(move || {
            if let Err(error) = shell::open_page(&release::page(version)) {
                in_window(move |app| {
                    app.toasts.problem(app, "update.failed", &error.to_string());
                });
            }
        });
        return;
    }
    if is_busy(app) {
        app.toasts.info(app, "update.busy", "update.busy_hint");
        return;
    }
    let state = app.ui.global::<UpdateState>();
    state.set_progress(0.0);
    state.set_stage(UpdateStage::Downloading);
    std::thread::spawn(move || {
        let result = download_and_run(version);
        in_window(move |app| {
            app.ui
                .global::<UpdateState>()
                .set_stage(UpdateStage::Available);
            match result {
                Ok(Obstacle::Busy) => app.toasts.info(app, "update.busy", "update.busy_hint"),
                Ok(Obstacle::SetupEnded) => {
                    let reason = app.texts().get("update.not_installed");
                    app.toasts.problem(app, "update.failed", &reason);
                }
                Err(error) => app.toasts.problem(app, "update.failed", &error.to_string()),
            }
        });
    });
}

/// Updating would end what the user is waiting for.
fn is_busy(app: &App) -> bool {
    app.ui.global::<AppState>().get_recording() || leaving::is_writing(app)
}

/// The same, asked from another thread. A hotkey may have started a recording that
/// the window does not show yet.
fn is_busy_now() -> bool {
    let is_recording = matches!(
        service::ask(&Request::Status),
        Ok(Response::Status(status)) if status.recording_seconds.is_some()
    );
    let (sender, answer) = channel();
    in_window(move |app| {
        // Somebody waits for this below.
        let _ = sender.send(is_busy(app));
    });
    // Without an answer, the window is closing.
    is_recording || answer.recv().unwrap_or(true)
}

/// Why this program still runs although it should have been replaced.
enum Obstacle {
    Busy,
    SetupEnded,
}

/// The installer closes this program and opens the new one, so this only returns
/// if that did not work.
fn download_and_run(version: Version) -> Result<Obstacle> {
    let mut last_shown = Instant::now();
    let installer = release::fetch_installer(version, |done, whole| {
        if whole == 0 || last_shown.elapsed() < PROGRESS_INTERVAL {
            return;
        }
        last_shown = Instant::now();
        let progress = done as f32 / whole as f32;
        in_window(move |app| app.ui.global::<UpdateState>().set_progress(progress));
    })?;
    if is_busy_now() {
        return Ok(Obstacle::Busy);
    }
    Command::new(&installer)
        .args(["/SILENT", "/SUPPRESSMSGBOXES", "/NORESTART"])
        .status()
        .map_err(|error| anyhow!("{}: {error}", installer.display()))?;
    Ok(Obstacle::SetupEnded)
}
