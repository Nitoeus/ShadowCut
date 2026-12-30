//! Finishes recordings before Windows sleeps, turns off or signs the user out.

use std::cell::OnceCell;
use std::sync::Arc;

use windows::Win32::Foundation::{HANDLE, HWND, LRESULT, WPARAM};
use windows::Win32::System::Power::RegisterSuspendResumeNotification;
use windows::Win32::System::Shutdown::{ShutdownBlockReasonCreate, ShutdownBlockReasonDestroy};
use windows::Win32::UI::WindowsAndMessaging::{
    DEVICE_NOTIFY_WINDOW_HANDLE, PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMESUSPEND, PBT_APMSUSPEND,
    WM_ENDSESSION, WM_POWERBROADCAST, WM_QUERYENDSESSION,
};
use windows::core::HSTRING;

use crate::controller::Controller;
use crate::plan::texts;

thread_local! {
    /// The window procedure only receives numbers, so the controller is found
    /// here. The tray also knows it, but may be busy when Windows calls.
    static CONTROLLER: OnceCell<Arc<Controller>> = const { OnceCell::new() };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Event {
    /// Windows asks whether the user may sign out. Turning off counts as well.
    MayEnd,
    Ends,
    /// Another program or the user did not want that.
    GoesOn,
    FallsAsleep,
    WokeUp,
    /// Follows after waking up, as soon as the user does something.
    UserIsThere,
}

impl Event {
    fn new(message: u32, wparam: WPARAM) -> Option<Self> {
        Some(match (message, wparam.0 as u32) {
            (WM_QUERYENDSESSION, _) => Self::MayEnd,
            (WM_ENDSESSION, 0) => Self::GoesOn,
            (WM_ENDSESSION, _) => Self::Ends,
            (WM_POWERBROADCAST, PBT_APMSUSPEND) => Self::FallsAsleep,
            (WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC) => Self::WokeUp,
            (WM_POWERBROADCAST, PBT_APMRESUMESUSPEND) => Self::UserIsThere,
            _ => return None,
        })
    }
}

/// Reacts to these events from now on. `window` must belong to this thread.
pub fn listen(window: HWND, controller: Arc<Controller>) {
    CONTROLLER.with(|listening| {
        listening.get_or_init(|| controller);
    });
    // Computers that only turn off their screen to sleep tell nobody else. The
    // others tell every window, so nothing is lost there if this fails.
    let _ =
        unsafe { RegisterSuspendResumeNotification(HANDLE(window.0), DEVICE_NOTIFY_WINDOW_HANDLE) };
}

/// Must see every message of the window. Returns `None` for other messages.
pub fn answer(window: HWND, message: u32, wparam: WPARAM) -> Option<LRESULT> {
    let event = Event::new(message, wparam)?;
    let controller = CONTROLLER.with(|listening| listening.get().cloned())?;
    match event {
        Event::MayEnd => {
            if controller.is_busy() {
                ask_for_time(window, &controller);
            }
        }
        // Windows ends this program as soon as it has the answer.
        Event::Ends => {
            controller.suspend();
            need_no_time(window);
        }
        Event::GoesOn => need_no_time(window),
        Event::FallsAsleep => controller.suspend(),
        Event::WokeUp => controller.resume(false),
        Event::UserIsThere => controller.resume(true),
    }
    let is_handled = message != WM_ENDSESSION;
    Some(LRESULT(is_handled.into()))
}

/// Windows waits thirty seconds instead of five for a program with a reason,
/// and shows it to the user. Without the reason, a recording is just cut off.
fn ask_for_time(window: HWND, controller: &Controller) {
    let reason = texts(&controller.settings()).get("record.running");
    let _ = unsafe { ShutdownBlockReasonCreate(window, &HSTRING::from(reason)) };
}

fn need_no_time(window: HWND) {
    // Fails if there was no reason, which is nearly always the case.
    let _ = unsafe { ShutdownBlockReasonDestroy(window) };
}

#[cfg(test)]
mod tests {
    use shadowcut_config::SettingsStore;
    use windows::Win32::UI::WindowsAndMessaging::{PBT_APMPOWERSTATUSCHANGE, WM_APP};

    use super::*;

    #[test]
    fn knows_what_windows_announces() {
        let event = |message, detail: u32| Event::new(message, WPARAM(detail as usize));
        assert_eq!(event(WM_QUERYENDSESSION, 0), Some(Event::MayEnd));
        assert_eq!(event(WM_ENDSESSION, 1), Some(Event::Ends));
        assert_eq!(event(WM_ENDSESSION, 0), Some(Event::GoesOn));
        let power = |detail| event(WM_POWERBROADCAST, detail);
        assert_eq!(power(PBT_APMSUSPEND), Some(Event::FallsAsleep));
        assert_eq!(power(PBT_APMRESUMEAUTOMATIC), Some(Event::WokeUp));
        assert_eq!(power(PBT_APMRESUMESUSPEND), Some(Event::UserIsThere));
        assert_eq!(power(PBT_APMPOWERSTATUSCHANGE), None);
        assert_eq!(event(WM_APP, PBT_APMSUSPEND), None);
    }

    #[test]
    fn never_stops_windows() {
        // No window has this number, so Windows itself is not involved.
        let window = HWND::default();
        let answer = |message, detail: u32| {
            answer(window, message, WPARAM(detail as usize)).map(|answer| answer.0)
        };
        assert_eq!(answer(WM_QUERYENDSESSION, 0), None);

        let file = format!("shadowcut-events-{}/settings.json", std::process::id());
        let store = SettingsStore::at(std::env::temp_dir().join(file));
        listen(window, Arc::new(Controller::new(store).unwrap()));
        assert_eq!(answer(WM_QUERYENDSESSION, 0), Some(1));
        assert_eq!(answer(WM_ENDSESSION, 0), Some(0));
        assert_eq!(answer(WM_ENDSESSION, 1), Some(0));
        assert_eq!(answer(WM_POWERBROADCAST, PBT_APMSUSPEND), Some(1));
        assert_eq!(answer(WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC), Some(1));
        assert_eq!(answer(WM_APP, 0), None);
    }
}
