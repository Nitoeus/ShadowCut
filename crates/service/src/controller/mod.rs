//! Does what the user asks for, and owns the session that records.

mod active;
mod clips;
mod marks;
mod notices;
mod retry;
mod supervision;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use anyhow::{Context, Result};
use shadowcut_config::{MicrophoneMode, Settings, SettingsStore};
use shadowcut_engine::MicrophoneGate;
use shadowcut_input::KeyChange;
use shadowcut_protocol::Status;

use self::active::Active;
use self::notices::Notices;
use self::retry::Retry;
use crate::autostart;
use crate::plan::needs_restart;
use crate::silence::Silence;
use crate::storage::StorageWatch;

/// Owns the recording session and keeps it in step with the settings.
pub struct Controller {
    store: SettingsStore,
    /// Taken for whole operations, so they happen one after another.
    state: Mutex<State>,
    /// Taken only briefly, like everything below. Neither the window nor a key
    /// ever waits for an operation.
    settings: Mutex<Settings>,
    recording: Mutex<Option<Recording>>,
    replay_running: AtomicBool,
    notices: Notices,
    gate: MicrophoneGate,
    storage: Mutex<StorageWatch>,
}

/// The recording that runs now.
struct Recording {
    since: Instant,
    file: PathBuf,
    /// How many moments were marked.
    marks: usize,
}

#[derive(Default)]
struct State {
    session: Option<Active>,
    /// Settings changed during a recording and apply once it ends.
    is_outdated: bool,
    retry: Retry,
    /// When memory that was only needed for starting or ending is given back.
    release_at: Option<Instant>,
    silence: Silence,
}

impl Controller {
    pub fn new(store: SettingsStore) -> Result<Self> {
        let settings = store.load()?;
        let mode = settings.audio.microphone_mode();
        let gate = MicrophoneGate::new(mode == MicrophoneMode::AlwaysOn);
        Ok(Self {
            store,
            state: Mutex::default(),
            settings: Mutex::new(settings),
            recording: Mutex::default(),
            replay_running: AtomicBool::new(false),
            notices: Notices::default(),
            gate,
            storage: Mutex::default(),
        })
    }

    pub fn status(&self) -> Status {
        let mut status = Status {
            replay_running: self.replay_running.load(Ordering::Relaxed),
            microphone_open: self.gate.is_open(),
            notice: self.notices.newest(),
            ..Status::default()
        };
        if let Some(recording) = &*lock(&self.recording) {
            status.recording_seconds = Some(recording.since.elapsed().as_secs());
            status.recording_file = Some(recording.file.clone());
            status.marks = recording.marks;
        }
        if let Some(file) = &status.recording_file {
            // It may have been moved or deleted, which the end will tell.
            status.recording_bytes = file.metadata().map_or(0, |data| data.len());
        }
        status
    }

    pub fn settings(&self) -> Settings {
        lock(&self.settings).clone()
    }

    /// Writes down again which program starts with Windows. This one may be a
    /// newer copy in another folder.
    pub fn renew_autostart(&self) {
        if self.settings().start_with_windows {
            // The old entry stays, and the settings show no change either.
            let _ = autostart::set(true);
        }
    }

    /// Saves and uses new settings. A running recording is not interrupted.
    pub fn apply(&self, settings: Settings) -> Result<()> {
        let settings = settings.sanitized();
        let mut state = lock(&self.state);
        let old = self.settings();
        self.store.save(&settings)?;
        if settings.start_with_windows != old.start_with_windows {
            autostart::set(settings.start_with_windows)
                .context("could not change what starts with Windows")?;
        }
        let restart = needs_restart(&old, &settings);
        self.use_settings(settings);
        if restart {
            state.is_outdated = true;
            state.retry.reset();
            self.update_session(&mut state);
        }
        Ok(())
    }

    fn use_settings(&self, new: Settings) {
        let mut settings = lock(&self.settings);
        let mode = new.audio.microphone_mode();
        if mode != settings.audio.microphone_mode() {
            self.gate.set_open(mode == MicrophoneMode::AlwaysOn);
        }
        *settings = new;
    }

    pub fn is_recording(&self) -> bool {
        lock(&self.recording).is_some()
    }

    pub fn microphone_key(&self, change: KeyChange) {
        // Held until the end, so that new settings come before or after this.
        let settings = lock(&self.settings);
        match (settings.audio.microphone_mode(), change) {
            (MicrophoneMode::PushToTalk, _) => self.gate.set_open(change == KeyChange::Pressed),
            (MicrophoneMode::Toggle, KeyChange::Pressed) => {
                self.gate.set_open(!self.gate.is_open());
            }
            _ => {}
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, mpsc};
    use std::time::Duration;

    use shadowcut_config::TrackId;

    use super::*;

    /// Uses the standard settings, with which nothing starts by itself. They
    /// are not saved anywhere.
    fn idle_controller() -> Arc<Controller> {
        let file = format!("shadowcut-idle-{}/settings.json", std::process::id());
        let store = SettingsStore::at(std::env::temp_dir().join(file));
        let controller = Controller::new(store).unwrap();
        assert!(!controller.settings().replay.enabled);
        Arc::new(controller)
    }

    #[test]
    fn talking_does_not_wait_for_a_replay_that_is_saved() {
        let controller = idle_controller();
        let mode = controller.settings().audio.microphone;
        assert_eq!(mode, MicrophoneMode::PushToTalk);
        // Saving holds this until the clip is complete.
        let saving = lock(&controller.state);
        let (sender, open) = mpsc::channel();
        let keyboard = Arc::clone(&controller);
        std::thread::spawn(move || {
            for change in [KeyChange::Pressed, KeyChange::Released] {
                keyboard.microphone_key(change);
                sender.send(keyboard.status().microphone_open).unwrap();
            }
        });
        for expected in [true, false] {
            assert_eq!(open.recv_timeout(Duration::from_secs(10)), Ok(expected));
        }
        assert!(controller.is_busy());
        drop(saving);
        assert!(!controller.is_busy());
    }

    #[test]
    fn another_microphone_mode_starts_closed_or_open() {
        let controller = idle_controller();
        let mut settings = controller.settings();
        let mut change = |mode| {
            settings.audio.microphone = mode;
            controller.use_settings(settings.clone());
            controller.status().microphone_open
        };
        assert!(change(MicrophoneMode::AlwaysOn));
        assert!(!change(MicrophoneMode::Toggle));
        controller.microphone_key(KeyChange::Pressed);
        controller.microphone_key(KeyChange::Released);
        // Other settings leave it as it is.
        assert!(change(MicrophoneMode::Toggle));
        assert!(!change(MicrophoneMode::PushToTalk));
        // Without its track, the keys do nothing.
        settings.audio.switch(&TrackId::Microphone, false);
        controller.use_settings(settings);
        controller.microphone_key(KeyChange::Pressed);
        assert!(!controller.status().microphone_open);
    }

    #[test]
    fn sleeping_without_a_recording_is_no_news() {
        let controller = idle_controller();
        controller.suspend();
        controller.resume(true);
        assert_eq!(controller.status(), Status::default());
    }
}
