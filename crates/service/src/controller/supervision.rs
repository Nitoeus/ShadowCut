use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use shadowcut_capture::CaptureError;
use shadowcut_config::Settings;
use shadowcut_engine::EngineError;
use shadowcut_platform::release_unused_memory;
use shadowcut_protocol::NoticeKind;

use super::active::{Active, Condition};
use super::{Controller, State, lock};
use crate::plan::texts;

/// After this time, a session has opened everything it needs. Graphics drivers
/// use several times more memory for starting than for running.
const SETTLED_AFTER: Duration = Duration::from_secs(10);
/// Seconds until Windows has found monitors, graphics and sound again.
const SHORT_BREAK: u32 = 5;
/// Windows also wakes up by itself, for updates, and sleeps again after two
/// minutes. Recording sound would keep it awake.
const BREAK_WITHOUT_USER: u32 = 180;
/// The replay comes back after this many seconds if Windows neither sleeps nor
/// ends, but does not tell.
const LONGEST_BREAK: u32 = 60;

/// Keeps the session running, and in step with the settings and the computer.
impl Controller {
    /// Notices failures and monitor changes. Runs about once per second.
    pub fn supervise(&self) {
        let mut state = lock(&self.state);
        let settings = self.settings();
        state.retry.count_down();
        self.check_session(&mut state, &settings);
        self.update_session(&mut state);
        if state.release_at.is_some_and(|time| Instant::now() >= time) {
            state.release_at = None;
            release_unused_memory();
        }
        // Looking through the folder must not hold up a recording.
        drop(state);
        self.watch_storage(&settings);
    }

    /// Whether ending now would lose something. That is a recording, or a clip
    /// that is being saved.
    pub fn is_busy(&self) -> bool {
        self.is_recording() || self.state.try_lock().is_err()
    }

    /// Finishes everything before the computer sleeps or the program ends.
    /// Nothing starts by itself until it is time to [`resume`](Self::resume).
    pub fn suspend(&self) {
        let mut state = lock(&self.state);
        state.retry.pause(LONGEST_BREAK);
        let recording = self.finish_recording(&mut state);
        self.end_session(&mut state);
        self.replay_running.store(false, Ordering::Relaxed);
        if let Some((file, silent)) = recording {
            // Problems were already turned into a notice for the user.
            let _ = self.report_saved(NoticeKind::RecordingSaved, file, silent);
        }
    }

    /// Lets the replay start again, soon if the user is there.
    pub fn resume(&self, is_user_there: bool) {
        let seconds = if is_user_there {
            SHORT_BREAK
        } else {
            BREAK_WITHOUT_USER
        };
        lock(&self.state).retry.pause(seconds);
    }

    /// Starts, restarts or ends the session as the settings require.
    pub(super) fn update_session(&self, state: &mut State) {
        if self.is_recording() {
            return;
        }
        let settings = self.settings();
        let wanted = settings.replay.enabled;
        if state.is_outdated || !wanted {
            self.end_session(state);
            state.is_outdated = false;
        }
        if wanted
            && state.session.is_none()
            && state.retry.is_due()
            && let Err(error) = self.start_session(state, &settings)
        {
            if error.is_interruption() {
                state.retry.pause(SHORT_BREAK);
            } else if state.retry.failed(NoticeKind::ReplayOff) {
                self.notices
                    .add_problem(NoticeKind::ReplayOff, &error.into());
            }
        }
        let is_running = wanted && state.session.is_some();
        self.replay_running.store(is_running, Ordering::Relaxed);
    }

    pub(super) fn start_session(
        &self,
        state: &mut State,
        settings: &Settings,
    ) -> shadowcut_engine::Result<()> {
        state.session = Some(Active::start(settings, &self.gate)?);
        state.release_at = Some(Instant::now() + SETTLED_AFTER);
        Ok(())
    }

    fn end_session(&self, state: &mut State) {
        let Some(active) = state.session.take() else {
            return;
        };
        state.release_at = Some(Instant::now() + SETTLED_AFTER);
        if let Err(error) = active.session.stop()
            && !error.is_interruption()
        {
            self.notices
                .add_problem(NoticeKind::CaptureFailed, &error.into());
        }
    }

    fn check_session(&self, state: &mut State, settings: &Settings) {
        let Some(active) = &mut state.session else {
            return;
        };
        for problem in active.session.take_problems() {
            let kind = match problem {
                EngineError::AudioSource { .. } => NoticeKind::SoundMissing,
                EngineError::ReplayStorage(_) => NoticeKind::ReplayOff,
                _ => {
                    *lock(&self.recording) = None;
                    NoticeKind::SaveFailed
                }
            };
            self.notices.add_problem(kind, &problem.into());
        }
        if active.is_proven() {
            state.retry.reset();
        }
        match active.check(settings) {
            Condition::Good => {}
            // A recording keeps its monitor and its size until the end.
            Condition::Outdated => state.is_outdated |= !self.is_recording(),
            Condition::Broken => self.give_up(state),
        }
    }

    /// Ends a session that captures nothing any more. What was recorded up to
    /// then still becomes a regular file.
    fn give_up(&self, state: &mut State) {
        let was_recording = lock(&self.recording).take().is_some();
        let Some(active) = state.session.take() else {
            return;
        };
        state.release_at = Some(Instant::now() + SETTLED_AFTER);
        let file = was_recording.then(|| active.session.stop_recording());
        // Without a reason, only Windows' list told that the monitor is gone.
        let reason = active.session.stop().err();
        let reason = reason.unwrap_or(EngineError::Capture(CaptureError::MonitorMissing));
        let is_news = if reason.is_interruption() {
            state.retry.pause(SHORT_BREAK);
            false
        } else {
            state.retry.failed(NoticeKind::CaptureFailed)
        };
        let reason = anyhow::Error::from(reason);
        match file {
            Some(Ok(path)) => {
                lock(&self.storage).clip_saved();
                let reason = Some(format!("{reason:#}"));
                let kind = NoticeKind::CaptureFailed;
                self.notices.add(kind, reason, Some(path));
            }
            Some(Err(error)) => {
                let kind = NoticeKind::SaveFailed;
                self.notices.add_problem(kind, &error.into());
            }
            None if is_news => {
                let kind = NoticeKind::CaptureFailed;
                self.notices.add_problem(kind, &reason);
            }
            None => {}
        }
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
        self.notices.add(kind, Some(detail), None);
    }
}
