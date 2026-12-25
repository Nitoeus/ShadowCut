use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_STYLE, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId,
    WS_CAPTION,
};

use crate::processes::process_name;

/// Programs that people use in full screen without playing a game.
const NOT_GAMES: [&str; 17] = [
    "applicationframehost",
    "brave",
    "chrome",
    "discord",
    "explorer",
    "firefox",
    "lockapp",
    "mpc-hc64",
    "msedge",
    "obs64",
    "opera",
    "powerpnt",
    "searchhost",
    "shadowcut",
    "spotify",
    "vivaldi",
    "vlc",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FullscreenApp {
    pub process_id: u32,
    pub name: String,
}

/// Finds the game the user is playing: the active window, if it fills its
/// monitor and does not belong to a program known not to be a game.
pub fn fullscreen_app() -> Option<FullscreenApp> {
    let window = unsafe { GetForegroundWindow() };
    if window.is_invalid() {
        return None;
    }
    // Maximized windows can fill a monitor too, but they keep their title bar.
    let style = unsafe { GetWindowLongPtrW(window, GWL_STYLE) } as u32;
    if style & WS_CAPTION.0 == WS_CAPTION.0 {
        return None;
    }

    let mut area = RECT::default();
    unsafe { GetWindowRect(window, &mut area) }.ok()?;
    let mut monitor = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let handle = unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST) };
    if !unsafe { GetMonitorInfoW(handle, &mut monitor) }.as_bool()
        || !covers(&area, &monitor.rcMonitor)
    {
        return None;
    }

    let mut process_id = 0;
    unsafe { GetWindowThreadProcessId(window, Some(&mut process_id)) };
    let name = process_name(process_id)?;
    (!NOT_GAMES.contains(&name.to_lowercase().as_str()))
        .then_some(FullscreenApp { process_id, name })
}

fn covers(window: &RECT, monitor: &RECT) -> bool {
    window.left <= monitor.left
        && window.top <= monitor.top
        && window.right >= monitor.right
        && window.bottom >= monitor.bottom
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn needs_the_whole_monitor() {
        let area = |left, top, right, bottom| RECT {
            left,
            top,
            right,
            bottom,
        };
        let monitor = area(0, 0, 2560, 1440);
        assert!(covers(&area(0, 0, 2560, 1440), &monitor));
        assert!(!covers(&area(0, 0, 2560, 1392), &monitor));
        assert!(!covers(&area(100, 0, 2660, 1440), &monitor));
    }
}
