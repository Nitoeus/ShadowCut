//! Records in the background: hotkeys, instant replay and the tray icon.
//!
//! The window is a separate program, so its memory is free while playing.
#![windows_subsystem = "windows"]

mod autostart;
mod controller;
mod overlay;
mod plan;
mod requests;
mod silence;
mod storage;
mod system_events;
mod tray;

use std::sync::Arc;

use anyhow::Result;
use shadowcut_config::SettingsStore;
use shadowcut_protocol::{ConnectionError, serve, service_pipe};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};

use crate::controller::Controller;
use crate::requests::Service;
use crate::tray::Tray;

fn main() -> Result<()> {
    // Fails only if it was already set, for example by a compatibility option.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };

    let controller = Arc::new(Controller::new(SettingsStore::for_user())?);
    let tray = Tray::create(Arc::clone(&controller))?;
    let service = Service::start(Arc::clone(&controller), tray.handle());

    let (failed, failure) = std::sync::mpsc::channel();
    let server = service.clone();
    let quit = tray.handle();
    std::thread::spawn(move || {
        let result = serve(&service_pipe(), move |request| server.answer(request));
        // The receiver only goes away together with the whole program.
        let _ = failed.send(result);
        quit.quit();
    });

    // Another running service answers within this time that its name is taken.
    if let Ok(Err(ConnectionError::AlreadyRunning)) =
        failure.recv_timeout(std::time::Duration::from_millis(200))
    {
        return Ok(());
    }
    controller.renew_autostart();
    service.begin();
    tray.run();
    service.shut_down();
    if let Ok(result) = failure.try_recv() {
        result?;
    }
    Ok(())
}
