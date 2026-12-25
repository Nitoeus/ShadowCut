use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::Gdi::{ClientToScreen, ScreenToClient};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VIRTUAL_KEY, VK_ESCAPE, VK_LBUTTON, VK_RBUTTON,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GA_ROOT, GetAncestor, GetCursorPos, GetSystemMetrics, SM_SWAPBUTTON, WindowFromPoint,
};

/// Where the mouse is on the screen.
pub fn position() -> Option<POINT> {
    let mut place = POINT::default();
    unsafe { GetCursorPos(&mut place) }.ok()?;
    Some(place)
}

/// Whether a window is what the user sees at a place of the screen.
pub fn is_over(window: HWND, place: POINT) -> bool {
    unsafe { GetAncestor(WindowFromPoint(place), GA_ROOT) == window }
}

/// From the page of a window to the screen.
pub fn on_screen(window: HWND, mut place: POINT) -> POINT {
    // Fails only when the window is gone.
    let _ = unsafe { ClientToScreen(window, &mut place) };
    place
}

/// From the screen to the page of a window.
pub fn in_window(window: HWND, mut place: POINT) -> POINT {
    let _ = unsafe { ScreenToClient(window, &mut place) };
    place
}

/// Whether the button that drags is held, also over other windows.
pub fn is_button_down() -> bool {
    // Windows reports the real button here, whatever the user chose.
    let is_swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
    is_down(if is_swapped { VK_RBUTTON } else { VK_LBUTTON })
}

pub fn is_escape_down() -> bool {
    is_down(VK_ESCAPE)
}

fn is_down(key: VIRTUAL_KEY) -> bool {
    let state = unsafe { GetAsyncKeyState(i32::from(key.0)) };
    state < 0
}
