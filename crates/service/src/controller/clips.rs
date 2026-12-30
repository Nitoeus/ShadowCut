use std::path::PathBuf;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use shadowcut_config::{RECORDING, REPLAY, Settings};
use shadowcut_engine::EngineError;
use shadowcut_platform::{fullscreen_app, new_file, running_programs, steam_name, without_engine};
use shadowcut_protocol::NoticeKind;

use super::{Controller, Recording, State, lock};
use crate::plan::texts;

/// Everything that becomes a file: recordings and saved replays.
impl Controller {
    pub fn toggle_recording(&self) {
        // Problems were already turned into a notice for the user.
        let _ = if self.is_recording() {
            self.stop_recording()
        } else {
            self.start_recording()
        };
    }

    pub fn start_recording(&self) -> Result<()> {
        let mut state = lock(&self.state);
        if self.is_recording() {
            return Err(EngineError::AlreadyRecording.into());
        }
        let result = self.begin_file(&mut state);
        match &result {
            Ok(path) => {
                *lock(&self.recording) = Some(Recording {
                    since: Instant::now(),
                    file: path.clone(),
                    marks: 0,
                });
                let path = Some(path.clone());
                self.notices.add(NoticeKind::RecordingStarted, None, path);
            }
            Err(error) => {
                self.notices.add_problem(NoticeKind::CaptureFailed, error);
                self.update_session(&mut state);
            }
        }
        result.map(drop)
    }

    pub fn stop_recording(&self) -> Result<()> {
        let mut state = lock(&self.state);
        let Some((file, silent)) = self.finish_recording(&mut state) else {
            return Err(EngineError::NotRecording.into());
        };
        self.update_session(&mut state);
        self.report_saved(NoticeKind::RecordingSaved, file, silent)
    }

    pub fn save_replay(&self) -> Result<()> {
        let mut state = lock(&self.state);
        let settings = self.settings();
        let length = Duration::from_secs(settings.replay.seconds.into());
        let result = state
            .session
            .as_ref()
            .ok_or_else(|| EngineError::ReplayOff.into())
            .and_then(|active| {
                let path = self.new_file(&settings, REPLAY)?;
                active.session.save_replay(&path, length)?;
                Ok(path)
            });
        let silent = self.silent_apps(&mut state, length);
        self.report_saved(NoticeKind::ReplaySaved, result, silent)
    }

    fn begin_file(&self, state: &mut State) -> Result<PathBuf> {
        let settings = self.settings();
        if state.session.is_none() {
            self.start_session(state, &settings)?;
        }
        let path = self.new_file(&settings, RECORDING)?;
        let active = state.session.as_ref().context("nothing is captured")?;
        active.session.start_recording(&path)?;
        Ok(path)
    }

    /// Completes the file of a running recording, and tells about apps that are
    /// missing in it.
    pub(super) fn finish_recording(
        &self,
        state: &mut State,
    ) -> Option<(Result<PathBuf>, Option<String>)> {
        let recording = lock(&self.recording).take()?;
        let silent = self.silent_apps(state, recording.since.elapsed());
        let file = state
            .session
            .as_ref()
            .ok_or(EngineError::NotRecording)
            .and_then(|active| active.session.stop_recording());
        Some((file.map_err(Into::into), silent))
    }

    fn new_file(&self, settings: &Settings, kind: &str) -> Result<PathBuf> {
        let game = fullscreen_app().map(|app| {
            steam_name(app.process_id).unwrap_or_else(|| without_engine(&app.name).to_owned())
        });
        new_file(&settings.output_folder, kind, game.as_deref())
            .with_context(|| format!("could not use {}", settings.output_folder.display()))
    }

    /// Tells which chosen apps run but made no sound during the last `length`.
    fn silent_apps(&self, state: &mut State, length: Duration) -> Option<String> {
        let active = state.session.as_ref()?;
        let apps = active.session.heard_apps(length);
        if apps.is_empty() {
            return None;
        }
        let silent = state.silence.news(&apps, &running_programs());
        let texts = texts(&self.settings());
        (!silent.is_empty()).then(|| texts.with("notice.app_silent", "app", &silent.join(", ")))
    }

    /// `silent` tells about apps that are missing in the file.
    pub(super) fn report_saved(
        &self,
        kind: NoticeKind,
        result: Result<PathBuf>,
        silent: Option<String>,
    ) -> Result<()> {
        match result {
            Ok(path) => {
                lock(&self.storage).clip_saved();
                self.notices.add(kind, silent, Some(path));
                Ok(())
            }
            Err(error) => {
                self.notices.add_problem(NoticeKind::SaveFailed, &error);
                Err(error)
            }
        }
    }
}
