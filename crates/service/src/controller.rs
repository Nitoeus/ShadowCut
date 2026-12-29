use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow};
use shadowcut_capture::Display;
use shadowcut_config::{MicrophoneMode, RECORDING, REPLAY, Settings, SettingsStore};
use shadowcut_engine::{EngineError, MicrophoneGate, Session};
use shadowcut_input::KeyChange;
use shadowcut_platform::{
    add_mark, fullscreen_app, new_file, release_unused_memory, running_programs, steam_name,
    time_since_boot, without_engine,
};
use shadowcut_protocol::{Notice, NoticeKind, Status};

use crate::autostart;
use crate::plan::{needs_restart, pick_display, session_settings, texts};
use crate::silence::Silence;
use crate::storage::StorageWatch;

/// Waits this long before trying again after capturing failed.
const RETRY_DELAY: Duration = Duration::from_secs(5);
/// After this time, a session has opened everything it needs. Graphics drivers
/// use several times more memory for starting than for running.
const SETTLED_AFTER: Duration = Duration::from_secs(10);

/// Owns the recording session and keeps it in step with the settings.
pub struct Controller {
    store: SettingsStore,
    /// Taken for whole operations, so they happen one after another.
    state: Mutex<State>,
    /// Taken only briefly, so the window never waits for an operation.
    status: Mutex<Status>,
    recording_since: Mutex<Option<Instant>>,
    gate: MicrophoneGate,
    storage: Mutex<StorageWatch>,
}

struct State {
    settings: Settings,
    session: Option<Active>,
    /// Settings changed during a recording and apply once it ends.
    is_outdated: bool,
    retry_at: Option<Instant>,
    /// When memory that was only needed for starting or ending is given back.
    release_at: Option<Instant>,
    silence: Silence,
}

struct Active {
    session: Session,
    display: Display,
}

impl Controller {
    pub fn new(store: SettingsStore) -> Result<Self> {
        let settings = store.load()?;
        let gate = MicrophoneGate::new(settings.audio.microphone == MicrophoneMode::AlwaysOn);
        Ok(Self {
            store,
            state: Mutex::new(State {
                settings,
                session: None,
                is_outdated: false,
                retry_at: None,
                release_at: None,
                silence: Silence::default(),
            }),
            status: Mutex::new(Status::default()),
            recording_since: Mutex::new(None),
            gate,
            storage: Mutex::default(),
        })
    }

    pub fn status(&self) -> Status {
        let recording_seconds =
            lock(&self.recording_since).map(|started| started.elapsed().as_secs());
        Status {
            recording_seconds,
            microphone_open: self.gate.is_open(),
            ..lock(&self.status).clone()
        }
    }

    pub fn settings(&self) -> Settings {
        lock(&self.state).settings.clone()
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
        self.store.save(&settings)?;
        if settings.start_with_windows != state.settings.start_with_windows {
            autostart::set(settings.start_with_windows)
                .context("could not change what starts with Windows")?;
        }
        if settings.audio.microphone != state.settings.audio.microphone {
            self.gate
                .set_open(settings.audio.microphone == MicrophoneMode::AlwaysOn);
        }
        let restart = needs_restart(&state.settings, &settings);
        state.settings = settings;
        if restart {
            state.is_outdated = true;
            state.retry_at = None;
            self.update_session(&mut state);
        }
        Ok(())
    }

    pub fn toggle_recording(&self) {
        // Problems were already turned into a notice for the user.
        let _ = if self.is_recording() {
            self.stop_recording()
        } else {
            self.start_recording()
        };
    }

    pub fn is_recording(&self) -> bool {
        lock(&self.recording_since).is_some()
    }

    pub fn start_recording(&self) -> Result<()> {
        let mut state = lock(&self.state);
        if self.is_recording() {
            return Err(EngineError::AlreadyRecording.into());
        }
        let result = self.begin_file(&mut state);
        match &result {
            Ok(path) => {
                *lock(&self.recording_since) = Some(Instant::now());
                self.notify(NoticeKind::RecordingStarted, None, Some(path.clone()));
            }
            Err(error) => {
                self.notify(NoticeKind::CaptureFailed, Some(error), None);
                self.update_session(&mut state);
            }
        }
        result.map(drop)
    }

    pub fn stop_recording(&self) -> Result<()> {
        let mut state = lock(&self.state);
        let Some(started) = lock(&self.recording_since).take() else {
            return Err(EngineError::NotRecording.into());
        };
        let silent = silent_apps(&mut state, started.elapsed());
        let result = state
            .session
            .as_ref()
            .ok_or(EngineError::NotRecording)
            .and_then(|active| active.session.stop_recording());
        self.update_session(&mut state);
        let result = result.map_err(Into::into);
        self.report_saved(NoticeKind::RecordingSaved, result, silent)
    }

    pub fn save_replay(&self) -> Result<()> {
        let mut state = lock(&self.state);
        let length = Duration::from_secs(state.settings.replay.seconds.into());
        let result = state
            .session
            .as_ref()
            .ok_or_else(|| EngineError::ReplayOff.into())
            .and_then(|active| {
                let path = self.new_file(&state.settings, REPLAY)?;
                active.session.save_replay(&path, length)?;
                Ok(path)
            });
        let silent = silent_apps(&mut state, length);
        self.report_saved(NoticeKind::ReplaySaved, result, silent)
    }

    /// Marks this moment in the running recording. Does nothing without one.
    pub fn mark_moment(&self) {
        // Another operation may take a while, and the moment must not move.
        let moment = time_since_boot();
        let state = lock(&self.state);
        if !self.is_recording() {
            return;
        }
        let marked = state
            .session
            .as_ref()
            .ok_or(EngineError::NotRecording)
            .and_then(|active| active.session.place_in_recording(moment))
            .map_err(anyhow::Error::from)
            .and_then(|(path, micros)| {
                add_mark(&path, micros).context("could not write the mark")?;
                Ok(micros)
            });
        match marked {
            Ok(micros) => self.notify_with(NoticeKind::MomentMarked, Some(clock(micros)), None),
            Err(error) => self.notify(NoticeKind::MarkFailed, Some(&error), None),
        }
    }

    pub fn microphone_key(&self, change: KeyChange) {
        let mode = lock(&self.state).settings.audio.microphone;
        match (mode, change) {
            (MicrophoneMode::PushToTalk, _) => self.gate.set_open(change == KeyChange::Pressed),
            (MicrophoneMode::Toggle, KeyChange::Pressed) => {
                self.gate.set_open(!self.gate.is_open());
            }
            _ => {}
        }
    }

    /// Notices failures and monitor changes. Runs about once per second.
    pub fn supervise(&self) {
        let mut state = lock(&self.state);
        if let Some(active) = &state.session {
            for problem in active.session.take_problems() {
                let kind = match problem {
                    EngineError::AudioSource { .. } => NoticeKind::SoundMissing,
                    EngineError::ReplayStorage(_) => NoticeKind::ReplayOff,
                    _ => {
                        *lock(&self.recording_since) = None;
                        NoticeKind::SaveFailed
                    }
                };
                self.notify(kind, Some(&problem.into()), None);
            }
            let has_failed = !active.session.is_running();
            let has_changed = !self.is_recording() && display_changed(&active.display);
            state.is_outdated |= has_failed || has_changed;
            if has_failed {
                *lock(&self.recording_since) = None;
            }
        }
        self.update_session(&mut state);
        if state.release_at.is_some_and(|time| Instant::now() >= time) {
            state.release_at = None;
            release_unused_memory();
        }
        let settings = state.settings.clone();
        // Looking through the folder must not hold up a recording.
        drop(state);
        self.watch_storage(&settings);
    }

    fn watch_storage(&self, settings: &Settings) {
        let Some((kind, size)) = lock(&self.storage).check(settings) else {
            return;
        };
        let texts = texts(settings);
        let key = if kind == NoticeKind::DiskLow {
            "notice.disk_low_detail"
        } else {
            "notice.clips_limit_detail"
        };
        let detail = texts.with(key, "size", &texts.size(size));
        self.notify_with(kind, Some(detail), None);
    }

    pub fn shut_down(&self) {
        if self.is_recording() {
            // Problems were already turned into a notice for the user.
            let _ = self.stop_recording();
        }
        self.end_session(&mut lock(&self.state));
    }

    fn begin_file(&self, state: &mut State) -> Result<PathBuf> {
        if state.session.is_none() {
            state.session = Some(start_session(&state.settings, &self.gate)?);
            state.release_at = Some(Instant::now() + SETTLED_AFTER);
        }
        let path = self.new_file(&state.settings, RECORDING)?;
        let active = state.session.as_ref().context("nothing is captured")?;
        active.session.start_recording(&path)?;
        Ok(path)
    }

    /// Starts, restarts or ends the session as the settings require.
    fn update_session(&self, state: &mut State) {
        if self.is_recording() {
            return;
        }
        let wanted = state.settings.replay.enabled;
        if state.is_outdated || !wanted {
            self.end_session(state);
            state.is_outdated = false;
        }
        let may_retry = state.retry_at.is_none_or(|time| Instant::now() >= time);
        if wanted && state.session.is_none() && may_retry {
            match start_session(&state.settings, &self.gate) {
                Ok(active) => {
                    state.session = Some(active);
                    state.retry_at = None;
                    state.release_at = Some(Instant::now() + SETTLED_AFTER);
                }
                Err(error) => {
                    // Tell the user once, not again with every new attempt.
                    if state.retry_at.is_none() {
                        self.notify(NoticeKind::ReplayOff, Some(&error), None);
                    }
                    state.retry_at = Some(Instant::now() + RETRY_DELAY);
                }
            }
        }
        lock(&self.status).replay_running = wanted && state.session.is_some();
    }

    fn end_session(&self, state: &mut State) {
        let Some(active) = state.session.take() else {
            return;
        };
        state.release_at = Some(Instant::now() + SETTLED_AFTER);
        if let Err(error) = active.session.stop() {
            self.notify(NoticeKind::CaptureFailed, Some(&error.into()), None);
        }
    }

    fn new_file(&self, settings: &Settings, kind: &str) -> Result<PathBuf> {
        let game = fullscreen_app().map(|app| {
            steam_name(app.process_id).unwrap_or_else(|| without_engine(&app.name).to_owned())
        });
        new_file(&settings.output_folder, kind, game.as_deref())
            .with_context(|| format!("could not use {}", settings.output_folder.display()))
    }

    /// `silent` tells about apps that are missing in the file.
    fn report_saved(
        &self,
        kind: NoticeKind,
        result: Result<PathBuf>,
        silent: Option<String>,
    ) -> Result<()> {
        match result {
            Ok(path) => {
                lock(&self.storage).clip_saved();
                self.notify_with(kind, silent, Some(path));
                Ok(())
            }
            Err(error) => {
                self.notify(NoticeKind::SaveFailed, Some(&error), None);
                Err(error)
            }
        }
    }

    fn notify(&self, kind: NoticeKind, error: Option<&anyhow::Error>, file: Option<PathBuf>) {
        self.notify_with(kind, error.map(|error| format!("{error:#}")), file);
    }

    fn notify_with(&self, kind: NoticeKind, detail: Option<String>, file: Option<PathBuf>) {
        let mut status = lock(&self.status);
        let id = status.notice.as_ref().map_or(1, |last| last.id + 1);
        status.notice = Some(Notice {
            id,
            kind,
            detail,
            file,
        });
    }
}

/// Tells which chosen apps run but made no sound during the last `length`.
fn silent_apps(state: &mut State, length: Duration) -> Option<String> {
    let active = state.session.as_ref()?;
    let apps = active.session.heard_apps(length);
    if apps.is_empty() {
        return None;
    }
    let silent = state.silence.news(&apps, &running_programs());
    let texts = texts(&state.settings);
    (!silent.is_empty()).then(|| texts.with("notice.app_silent", "app", &silent.join(", ")))
}

/// Such as `0:01:05`.
fn clock(micros: i64) -> String {
    let seconds = micros / 1_000_000;
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    format!("{hours}:{minutes:02}:{seconds:02}")
}

fn start_session(settings: &Settings, gate: &MicrophoneGate) -> Result<Active> {
    let display = pick_display(settings, Display::all()?).ok_or_else(|| anyhow!("no monitor"))?;
    let session = Session::start(&display, &session_settings(settings, &display, gate))?;
    Ok(Active { session, display })
}

/// Games may change the resolution, and monitors can be unplugged.
fn display_changed(display: &Display) -> bool {
    // Fails for a moment while Windows rearranges the monitors.
    let Ok(displays) = Display::all() else {
        return false;
    };
    let mode = |display: &Display| (display.width, display.height, display.refresh_hz);
    displays
        .iter()
        .find(|current| current.name == display.name)
        .is_none_or(|current| mode(current) != mode(display))
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;
    use shadowcut_platform::marks_of;

    #[test]
    fn marks_are_shown_like_a_clock() {
        assert_eq!(clock(65_900_000), "0:01:05");
        assert_eq!(clock(3_723_000_000), "1:02:03");
    }

    /// Records the real screen for a few seconds.
    #[test]
    #[ignore = "needs a monitor and NVENC"]
    fn marks_moments_of_a_recording() {
        let folder = std::env::temp_dir().join(format!("shadowcut-marked-{}", std::process::id()));
        let store = SettingsStore::at(folder.join("settings.json"));
        let mut settings = Settings {
            output_folder: folder.join("videos"),
            ..Settings::default()
        };
        settings.audio.microphone = MicrophoneMode::Off;
        store.save(&settings).unwrap();
        let controller = Controller::new(store).unwrap();
        // Without a recording, there is nothing to mark.
        controller.mark_moment();
        assert_eq!(controller.status().notice, None);

        controller.start_recording().unwrap();
        for _ in 0..2 {
            std::thread::sleep(Duration::from_millis(1500));
            controller.mark_moment();
            let notice = controller.status().notice.unwrap();
            assert_eq!(notice.kind, NoticeKind::MomentMarked, "{:?}", notice.detail);
        }
        controller.stop_recording().unwrap();
        let video = controller.status().notice.unwrap().file.unwrap();
        let marks = marks_of(&video);
        println!("{marks:?}");
        assert_eq!(marks.len(), 2);
        assert!((1_000_000..1_800_000).contains(&marks[0]));
        assert!((1_450_000..1_700_000).contains(&(marks[1] - marks[0])));
        std::fs::remove_dir_all(folder).unwrap();
    }
}
