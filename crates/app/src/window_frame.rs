//! The frame that Windows draws around the window.

use std::cell::Cell;

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    EnableMenuItem, GWL_STYLE, GetClientRect, GetSystemMenu, GetWindowLongW, GetWindowRect,
    HTCAPTION, HTCLIENT, HTMAXBUTTON, HTTOP, IsZoomed, MF_BYCOMMAND, MF_ENABLED, MF_GRAYED,
    NCCALCSIZE_PARAMS, PostMessageW, SC_CLOSE, SC_MAXIMIZE, SC_MINIMIZE, SC_MOVE, SC_RESTORE,
    SC_SIZE, SIZE_MAXIMIZED, SIZE_RESTORED, SM_CXPADDEDBORDER, SM_CYSIZEFRAME, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos, TPM_RETURNCMD,
    TrackPopupMenu, WM_CLOSE, WM_DPICHANGED, WM_EXITSIZEMOVE, WM_NCCALCSIZE, WM_NCDESTROY,
    WM_NCHITTEST, WM_NCLBUTTONDBLCLK, WM_NCLBUTTONDOWN, WM_NCLBUTTONUP, WM_NCMOUSELEAVE,
    WM_NCMOUSEMOVE, WM_NCRBUTTONUP, WM_QUERYENDSESSION, WM_SETTINGCHANGE, WM_SIZE, WM_SYSCOMMAND,
    WS_THICKFRAME,
};

use crate::app::in_window;
use crate::look;
use crate::title_bar::{self, Part};
use crate::window_place;
use crate::windows_look;

/// Tells this subclass apart from others of the same window.
const SUBCLASS: usize = 1;
const NORMAL_DPI: f32 = 96.0;

/// What the buttons of the window do.
#[derive(Clone, Copy)]
pub enum Command {
    Minimize,
    ToggleMaximized,
    Close,
}

thread_local! {
    /// The mouse went down on the button that maximizes.
    static PRESSED: Cell<bool> = const { Cell::new(false) };
    static DPI: Cell<u32> = const { Cell::new(0) };
}

/// Removes the thin gray line that Windows draws around a window.
pub fn remove_border(window: HWND) {
    let color = COLORREF(DWMWA_COLOR_NONE);
    // Windows 10 has no such setting, and looks fine without it.
    let _ = unsafe {
        DwmSetWindowAttribute(
            window,
            DWMWA_BORDER_COLOR,
            std::ptr::from_ref(&color).cast(),
            size_of_val(&color) as u32,
        )
    };
}

/// Lets the page fill the place of the title bar. Everything else of the frame
/// stays, such as its shadow and the edges that change its size.
pub fn take_over_title_bar(window: HWND) -> bool {
    DPI.set(unsafe { GetDpiForWindow(window) });
    let is_ours = unsafe { SetWindowSubclass(window, Some(handle), SUBCLASS, 0) }.as_bool();
    is_ours && update_frame(window)
}

/// Does the same as the buttons in the title bar of Windows.
pub fn run(window: HWND, command: Command) {
    let command = match command {
        Command::Minimize => SC_MINIMIZE,
        Command::ToggleMaximized if unsafe { IsZoomed(window) }.as_bool() => SC_RESTORE,
        Command::ToggleMaximized => SC_MAXIMIZE,
        Command::Close => SC_CLOSE,
    };
    send(window, command);
}

fn send(window: HWND, command: u32) {
    // Fails only when the window is gone.
    let _ = unsafe {
        PostMessageW(
            Some(window),
            WM_SYSCOMMAND,
            WPARAM(command as usize),
            LPARAM(0),
        )
    };
}

fn update_frame(window: HWND) -> bool {
    let flags = SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
    unsafe { SetWindowPos(window, None, 0, 0, 0, 0, flags) }.is_ok()
}

unsafe extern "system" fn handle(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    let forward = || unsafe { DefSubclassProc(window, message, wparam, lparam) };
    let is_at = |part: u32| wparam.0 == part as usize;
    match message {
        // Then the page fills the screen, and there is no frame.
        WM_NCCALCSIZE | WM_NCHITTEST if !has_frame(window) => forward(),
        WM_NCCALCSIZE if wparam.0 != 0 => {
            let page = unsafe { &raw mut (*(lparam.0 as *mut NCCALCSIZE_PARAMS)).rgrc[0].top };
            let top = unsafe { *page };
            let result = forward();
            // The frame of a maximized window lies outside of the screen.
            let hidden = if unsafe { IsZoomed(window) }.as_bool() {
                frame_height(window)
            } else {
                0
            };
            unsafe { *page = top + hidden };
            result
        }
        WM_NCHITTEST => {
            let place = point(lparam);
            hit_test(window, place).map_or_else(forward, |part| LRESULT(part as isize))
        }
        WM_NCMOUSEMOVE => {
            let is_hovered = is_at(HTMAXBUTTON);
            title_bar::maximize_hovered(is_hovered);
            if is_hovered {
                watch_mouse(window);
            }
            forward()
        }
        WM_NCMOUSELEAVE => {
            PRESSED.set(false);
            title_bar::maximize_hovered(false);
            forward()
        }
        // Windows would draw a button of its own.
        WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK if is_at(HTMAXBUTTON) => {
            title_bar::pressed();
            PRESSED.set(true);
            LRESULT(0)
        }
        WM_NCLBUTTONUP if is_at(HTMAXBUTTON) => {
            if PRESSED.take() {
                run(window, Command::ToggleMaximized);
            }
            LRESULT(0)
        }
        WM_NCLBUTTONDOWN => {
            title_bar::pressed();
            forward()
        }
        // Windows only shows the menu for a title bar that it draws itself.
        WM_NCRBUTTONUP if is_at(HTCAPTION) => {
            title_bar::pressed();
            show_menu(window, point(lparam));
            LRESULT(0)
        }
        WM_SIZE => {
            let result = forward();
            if is_at(SIZE_MAXIMIZED) || is_at(SIZE_RESTORED) {
                title_bar::maximized(is_at(SIZE_MAXIMIZED));
            }
            result
        }
        WM_SETTINGCHANGE => {
            if windows_look::is_meant(lparam) {
                in_window(look::follow_windows);
            }
            forward()
        }
        WM_DPICHANGED => {
            let before = page_size(window);
            let result = forward();
            keep_size(window, before);
            result
        }
        // In full screen, it would remember the size of the screen.
        WM_EXITSIZEMOVE | WM_CLOSE | WM_QUERYENDSESSION if has_frame(window) => {
            window_place::remember(window);
            forward()
        }
        WM_NCDESTROY => {
            // Windows removes it anyway together with the window.
            let _ = unsafe { RemoveWindowSubclass(window, Some(handle), SUBCLASS) };
            forward()
        }
        _ => forward(),
    }
}

/// The window library takes the frame away for a full screen.
fn has_frame(window: HWND) -> bool {
    let style = unsafe { GetWindowLongW(window, GWL_STYLE) };
    style as u32 & WS_THICKFRAME.0 != 0
}

/// The place in the title bar, or `None` where Windows knows best.
fn hit_test(window: HWND, on_screen: POINT) -> Option<u32> {
    let mut place = on_screen;
    let size = page_size(window)?;
    let is_inside = unsafe { ScreenToClient(window, &mut place) }.as_bool()
        && (0..size.x).contains(&place.x)
        && (0..size.y).contains(&place.y);
    if !is_inside {
        return None;
    }
    // The upper edge lies in the page, unlike the others.
    if place.y < frame_height(window) / 2 && !unsafe { IsZoomed(window) }.as_bool() {
        return Some(HTTOP);
    }
    let scale = unsafe { GetDpiForWindow(window) } as f32 / NORMAL_DPI;
    let [x, y, width] = [place.x, place.y, size.x].map(|length| length as f32 / scale);
    Some(match title_bar::part_at(x, y, width) {
        Part::Page => HTCLIENT,
        Part::Caption => HTCAPTION,
        Part::Maximize => HTMAXBUTTON,
    })
}

/// Reports when the mouse leaves the button again.
fn watch_mouse(window: HWND) {
    let mut request = TRACKMOUSEEVENT {
        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: TME_LEAVE | TME_NONCLIENT,
        hwndTrack: window,
        dwHoverTime: 0,
    };
    // Without it, the button only stays lit until the mouse is used again.
    let _ = unsafe { TrackMouseEvent(&mut request) };
}

fn show_menu(window: HWND, place: POINT) {
    let is_maximized = unsafe { IsZoomed(window) }.as_bool();
    let menu = unsafe { GetSystemMenu(window, false) };
    for (command, is_useful) in [
        (SC_RESTORE, is_maximized),
        (SC_MOVE, !is_maximized),
        (SC_SIZE, !is_maximized),
        (SC_MAXIMIZE, !is_maximized),
    ] {
        let state = if is_useful { MF_ENABLED } else { MF_GRAYED };
        // Reports the state before, not success.
        let _ = unsafe { EnableMenuItem(menu, command, MF_BYCOMMAND | state) };
    }
    let chosen =
        unsafe { TrackPopupMenu(menu, TPM_RETURNCMD, place.x, place.y, None, window, None) };
    if chosen.0 != 0 {
        send(window, chosen.0 as u32);
    }
}

/// The window library adds the height of a title bar whenever the scale of the
/// screen changes, although this window has none.
fn keep_size(window: HWND, before: Option<POINT>) {
    let dpi = unsafe { GetDpiForWindow(window) };
    let old_dpi = DPI.replace(dpi);
    let (Some(before), Some(now)) = (before, page_size(window)) else {
        return;
    };
    let mut frame = RECT::default();
    if unsafe { IsZoomed(window) }.as_bool()
        || unsafe { GetWindowRect(window, &mut frame) }.is_err()
    {
        return;
    }
    let too_high = now.y - scaled(before.y, old_dpi, dpi);
    let (width, height) = (
        frame.right - frame.left,
        frame.bottom - frame.top - too_high,
    );
    let flags = SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE;
    // The window stays a little too high if this fails.
    let _ = unsafe { SetWindowPos(window, None, 0, 0, width, height, flags) };
}

fn scaled(length: i32, from_dpi: u32, to_dpi: u32) -> i32 {
    (f64::from(length) * f64::from(to_dpi) / f64::from(from_dpi.max(1))).round() as i32
}

/// The width and height of what the program draws.
fn page_size(window: HWND) -> Option<POINT> {
    let mut page = RECT::default();
    unsafe { GetClientRect(window, &mut page) }.ok()?;
    Some(POINT {
        x: page.right,
        y: page.bottom,
    })
}

/// The part of the frame that changes the size of the window.
fn frame_height(window: HWND) -> i32 {
    let dpi = unsafe { GetDpiForWindow(window) };
    let metric = |index| unsafe { GetSystemMetricsForDpi(index, dpi) };
    metric(SM_CYSIZEFRAME) + metric(SM_CXPADDEDBORDER)
}

/// Unpacks a place on the screen, which may be negative on a second monitor.
fn point(lparam: LPARAM) -> POINT {
    POINT {
        x: i32::from(lparam.0 as i16),
        y: i32::from((lparam.0 >> 16) as i16),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unpacks_places_left_of_the_main_monitor() {
        let packed = LPARAM(0x0010_FFF0);
        assert_eq!(point(packed), POINT { x: -16, y: 16 });
    }

    #[test]
    fn lengths_follow_the_scale_of_the_screen() {
        assert_eq!(scaled(760, 96, 144), 1140);
        assert_eq!(scaled(1140, 144, 96), 760);
    }
}
