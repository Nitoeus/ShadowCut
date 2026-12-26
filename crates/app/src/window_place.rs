//! Remembers how large the window was and where. The first time, it gets most of
//! the screen.

use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::{Deserialize, Serialize};
use shadowcut_config::replace_file;
use shadowcut_platform::app_data_folder;
use slint::{PhysicalPosition, PhysicalSize};
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY, MONITORINFO,
    MonitorFromPoint, MonitorFromRect,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowPlacement, SW_SHOWMAXIMIZED, SW_SHOWMINIMIZED, SW_SHOWNORMAL, SetWindowPlacement,
    WINDOWPLACEMENT, WPF_RESTORETOMAXIMIZED,
};

/// How much of the screen a new window covers, in percent.
const FIRST_SHARE: i32 = 80;
/// Windows counts the invisible frame, so a window may reach a little further
/// than its screen.
const FRAME: i32 = 24;
/// What must be on a screen, so the mouse can take the window.
const REACHABLE: i32 = 120;

/// The window while it is not maximized, in pixels of the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    left: i32,
    top: i32,
    width: i32,
    height: i32,
    maximized: bool,
}

impl Place {
    fn rect(self) -> RECT {
        RECT {
            left: self.left,
            top: self.top,
            right: self.left + self.width,
            bottom: self.top + self.height,
        }
    }

    fn centered(area: RECT) -> Self {
        let (across, down) = (area.right - area.left, area.bottom - area.top);
        let (width, height) = (across * FIRST_SHARE / 100, down * FIRST_SHARE / 100);
        Self {
            left: area.left + (across - width) / 2,
            top: area.top + (down - height) / 2,
            width,
            height,
            maximized: false,
        }
    }

    /// Moves the window back to a screen that is smaller now, or was somewhere
    /// else.
    fn within(self, area: RECT) -> Self {
        let width = self.width.min(area.right - area.left + FRAME);
        let height = self.height.min(area.bottom - area.top + FRAME);
        let is_reachable = self.left + width >= area.left + REACHABLE
            && self.left <= area.right - REACHABLE
            && self.top >= area.top - FRAME
            && self.top <= area.bottom - REACHABLE;
        let (left, top) = if is_reachable {
            (self.left, self.top)
        } else {
            (
                self.left.min(area.right - width).max(area.left),
                self.top.min(area.bottom - height).max(area.top),
            )
        };
        Self {
            left,
            top,
            width,
            height,
            ..self
        }
    }
}

/// Where the window belongs. It gets nearly there before it is visible, so it
/// does not jump.
pub fn prepare(window: &slint::Window) -> Place {
    let place = match read(&file()) {
        Some(place) => {
            let screen = unsafe { MonitorFromRect(&place.rect(), MONITOR_DEFAULTTONEAREST) };
            work_area(screen).map_or(place, |area| place.within(area))
        }
        None => {
            let screen = unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) };
            let Some(area) = work_area(screen) else {
                return Place::centered(RECT {
                    right: 1280,
                    bottom: 800,
                    ..RECT::default()
                });
            };
            Place::centered(area)
        }
    };
    window.set_position(PhysicalPosition::new(place.left, place.top));
    window.set_size(PhysicalSize::new(place.width as u32, place.height as u32));
    window.set_maximized(place.maximized);
    place
}

/// Puts the window exactly there, now that it has its final frame.
pub fn apply(window: HWND, place: Place) {
    let show = if place.maximized {
        SW_SHOWMAXIMIZED
    } else {
        SW_SHOWNORMAL
    };
    let placement = WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        showCmd: show.0 as u32,
        rcNormalPosition: place.rect(),
        ..WINDOWPLACEMENT::default()
    };
    // Otherwise it stays nearly there.
    let _ = unsafe { SetWindowPlacement(window, &placement) };
}

/// Stores where the window is. Only the next start would notice a problem, so
/// it does not disturb anyone.
pub fn remember(window: HWND) {
    if let Some(place) = place_of(window)
        && read(&file()) != Some(place)
    {
        let _ = write(&file(), place);
    }
}

fn place_of(window: HWND) -> Option<Place> {
    let mut placement = WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        ..WINDOWPLACEMENT::default()
    };
    unsafe { GetWindowPlacement(window, &mut placement) }.ok()?;
    let normal = placement.rcNormalPosition;
    let shown = placement.showCmd;
    Some(Place {
        left: normal.left,
        top: normal.top,
        width: normal.right - normal.left,
        height: normal.bottom - normal.top,
        maximized: shown == SW_SHOWMAXIMIZED.0 as u32
            || (shown == SW_SHOWMINIMIZED.0 as u32
                && placement.flags.contains(WPF_RESTORETOMAXIMIZED)),
    })
}

/// The screen without the taskbar.
fn work_area(screen: HMONITOR) -> Option<RECT> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..MONITORINFO::default()
    };
    unsafe { GetMonitorInfoW(screen, &mut info) }
        .as_bool()
        .then_some(info.rcWork)
}

fn file() -> PathBuf {
    app_data_folder().join("window.json")
}

fn read(file: &Path) -> Option<Place> {
    let place: Place = serde_json::from_str(&std::fs::read_to_string(file).ok()?).ok()?;
    (place.width > 0 && place.height > 0).then_some(place)
}

fn write(file: &Path, place: Place) -> Result<()> {
    Ok(replace_file(file, &serde_json::to_string(&place)?)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: RECT = RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1040,
    };

    fn place(left: i32, top: i32, width: i32, height: i32) -> Place {
        Place {
            left,
            top,
            width,
            height,
            maximized: false,
        }
    }

    #[test]
    fn a_new_window_covers_most_of_the_screen() {
        assert_eq!(Place::centered(SCREEN), place(192, 104, 1536, 832));
    }

    #[test]
    fn a_window_stays_where_it_can_be_reached() {
        let snapped = place(-7, 0, 974, 1047);
        assert_eq!(snapped.within(SCREEN), snapped);
        // The second screen is gone.
        let lost = place(2400, 200, 1000, 700);
        assert_eq!(lost.within(SCREEN), place(920, 200, 1000, 700));
        let above = place(100, -900, 1000, 700);
        assert_eq!(above.within(SCREEN), place(100, 0, 1000, 700));
        // The screen was larger.
        let large = place(0, 0, 3840, 2100);
        assert_eq!(large.within(SCREEN), place(0, 0, 1944, 1064));
    }

    #[test]
    fn remembers_the_place() {
        let folder = std::env::temp_dir().join(format!("shadowcut-place-{}", std::process::id()));
        let file = folder.join("window.json");
        assert_eq!(read(&file), None);
        write(&file, place(-7, 0, 974, 1047)).unwrap();
        assert_eq!(read(&file), Some(place(-7, 0, 974, 1047)));
        std::fs::write(&file, "{}").unwrap();
        assert_eq!(read(&file), None);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
