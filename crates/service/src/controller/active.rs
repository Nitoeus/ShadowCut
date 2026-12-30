use std::time::{Duration, Instant};

use shadowcut_capture::{CaptureError, Display};
use shadowcut_config::Settings;
use shadowcut_engine::{MicrophoneGate, Result, Session};

use crate::plan::{pick_display, session_settings};

/// Monitors go away for a moment when their resolution changes. One that is
/// missing in this many checks in a row was unplugged or turned off.
const PATIENCE: u32 = 3;
/// A session that failed to start properly does not run for this long.
const PROVEN_AFTER: Duration = Duration::from_secs(60);

/// A session and the monitor that it captures.
pub struct Active {
    pub session: Session,
    monitor: Monitor,
    started: Instant,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Condition {
    Good,
    /// Works, but another monitor or resolution should be captured by now.
    Outdated,
    /// Captures nothing any more.
    Broken,
}

impl Active {
    pub fn start(settings: &Settings, gate: &MicrophoneGate) -> Result<Self> {
        let display =
            pick_display(settings, Display::all()?).ok_or(CaptureError::MonitorMissing)?;
        let session = Session::start(&display, &session_settings(settings, &display, gate))?;
        Ok(Self {
            session,
            monitor: Monitor::new(Mode::of(&display)),
            started: Instant::now(),
        })
    }

    pub fn is_proven(&self) -> bool {
        self.started.elapsed() >= PROVEN_AFTER
    }

    /// Runs about once per second.
    pub fn check(&mut self, settings: &Settings) -> Condition {
        if !self.session.is_running() {
            return Condition::Broken;
        }
        // Fails for a moment while Windows rearranges the monitors.
        let Ok(displays) = Display::all() else {
            return Condition::Good;
        };
        let connected: Vec<_> = displays.iter().map(Mode::of).collect();
        let wanted = pick_display(settings, displays);
        self.monitor
            .compare(&connected, wanted.as_ref().map(Mode::of).as_ref())
    }
}

/// What a session depends on. Games may change it, and so may the user.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Mode {
    monitor: String,
    size: (u32, u32),
    refresh_hz: u32,
}

impl Mode {
    fn of(display: &Display) -> Self {
        Self {
            monitor: display.name.clone(),
            size: (display.width, display.height),
            refresh_hz: display.refresh_hz,
        }
    }
}

/// The captured monitor, as it was when the session started.
struct Monitor {
    mode: Mode,
    /// Checks in a row that did not find it.
    misses: u32,
}

impl Monitor {
    fn new(mode: Mode) -> Self {
        Self { mode, misses: 0 }
    }

    /// `wanted` is what a new session would capture.
    fn compare(&mut self, connected: &[Mode], wanted: Option<&Mode>) -> Condition {
        let mut monitors = connected.iter().map(|mode| &mode.monitor);
        if monitors.any(|monitor| *monitor == self.mode.monitor) {
            self.misses = 0;
        } else {
            self.misses += 1;
        }
        if self.misses >= PATIENCE {
            Condition::Broken
        } else if wanted == Some(&self.mode) {
            Condition::Good
        } else {
            Condition::Outdated
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode(monitor: &str, height: u32, refresh_hz: u32) -> Mode {
        Mode {
            monitor: monitor.to_owned(),
            size: (height * 16 / 9, height),
            refresh_hz,
        }
    }

    #[test]
    fn follows_the_resolution_and_the_chosen_monitor() {
        let (left, right) = (mode("left", 1440, 144), mode("right", 1080, 60));
        let mut monitor = Monitor::new(left.clone());
        let both = [left.clone(), right.clone()];
        assert_eq!(monitor.compare(&both, Some(&left)), Condition::Good);
        // The user chose the other one, which was turned on just now.
        assert_eq!(monitor.compare(&both, Some(&right)), Condition::Outdated);
        for changed in [mode("left", 1080, 144), mode("left", 1440, 60)] {
            let connected = [changed.clone(), right.clone()];
            let condition = monitor.compare(&connected, Some(&changed));
            assert_eq!(condition, Condition::Outdated);
        }
    }

    #[test]
    fn a_monitor_may_be_missing_for_a_moment() {
        let (left, right) = (mode("left", 1440, 144), mode("right", 1080, 60));
        let mut monitor = Monitor::new(left.clone());
        let mut without = |wanted: Option<&Mode>| {
            let connected: Vec<_> = wanted.into_iter().cloned().collect();
            monitor.compare(&connected, wanted)
        };
        assert_eq!(without(Some(&right)), Condition::Outdated);
        assert_eq!(without(None), Condition::Outdated);
        assert_eq!(without(Some(&left)), Condition::Good);
        // It starts to count again.
        assert_eq!(without(Some(&right)), Condition::Outdated);
        assert_eq!(without(Some(&right)), Condition::Outdated);
        assert_eq!(without(Some(&right)), Condition::Broken);
    }
}
