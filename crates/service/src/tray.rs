use std::cell::RefCell;
use std::sync::Arc;

use anyhow::{Context, Result};
use shadowcut_i18n::{Language, Texts};
use shadowcut_platform::app_name;
use shadowcut_protocol::{Notice, Status};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_NOSOUND, NIIF_USER, NIIF_WARNING, NIM_ADD,
    NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, GetCursorPos, GetMessageW, HICON, LoadIconW, MF_SEPARATOR, MF_STRING, MSG,
    PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW, SetForegroundWindow,
    TPM_NONOTIFY, TPM_RETURNCMD, TrackPopupMenu, WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WM_CLOSE,
    WM_DESTROY, WM_LBUTTONUP, WM_RBUTTONUP, WNDCLASSW,
};
use windows::core::{HSTRING, PCWSTR, w};

use crate::controller::Controller;
use crate::overlay::Overlay;
use crate::system_events;

const ICON_ID: u32 = 1;
/// The folder of clips without a game.
const DESKTOP: &str = "Desktop";
/// Resource number of the program icon.
const ICON_RESOURCE: PCWSTR = PCWSTR(std::ptr::without_provenance(1));
/// Sent by Windows when the user clicks the icon.
const TRAY_CLICK: u32 = WM_APP + 1;
/// Sent by the service when the status may have changed.
const TRAY_REFRESH: u32 = WM_APP + 2;

const WINDOW_PROGRAM: &str = "ShadowCut.exe";

const OPEN: usize = 1;
const RECORD: usize = 2;
const SAVE_REPLAY: usize = 3;
const QUIT: usize = 4;

thread_local! {
    /// The window procedure only receives numbers, so the tray is found here.
    static TRAY: RefCell<Option<TrayState>> = const { RefCell::new(None) };
}

/// The icon next to the clock. Lives on the thread that created it.
pub struct Tray {
    window: HWND,
}

/// Lets other threads talk to the tray icon.
#[derive(Clone, Copy)]
pub struct TrayHandle(isize);

struct TrayState {
    controller: Arc<Controller>,
    icon: HICON,
    /// Windows' own notifications are used if it is missing.
    overlay: Option<Overlay>,
    last_notice: u64,
    was_recording: bool,
    /// Windows announces with this message that the taskbar was restarted.
    taskbar_created: u32,
}

impl Tray {
    pub fn create(controller: Arc<Controller>) -> Result<Self> {
        let instance = unsafe { GetModuleHandleW(None) }?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance.into(),
            lpszClassName: w!("ShadowCutService"),
            ..Default::default()
        };
        unsafe { RegisterClassW(&class) };
        // A hidden normal window, because message-only windows are not told when
        // the taskbar restarts or Windows ends.
        let window = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                class.lpszClassName,
                w!("ShadowCut"),
                WINDOW_STYLE::default(),
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance.into()),
                None,
            )
        }?;
        let icon = unsafe { LoadIconW(Some(instance.into()), ICON_RESOURCE) }
            .context("the program icon is missing")?;
        system_events::listen(window, Arc::clone(&controller));
        TRAY.set(Some(TrayState {
            controller,
            icon,
            overlay: Overlay::create().ok(),
            last_notice: 0,
            was_recording: false,
            taskbar_created: unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) },
        }));
        Ok(Self { window })
    }

    pub fn handle(&self) -> TrayHandle {
        TrayHandle(self.window.0 as isize)
    }

    /// Shows the icon and handles clicks until the program should end.
    pub fn run(&self) {
        with_tray(|tray| tray.show_icon(self.window));
        let mut message = MSG::default();
        while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
            unsafe { DispatchMessageW(&message) };
        }
        let data = icon_data(self.window);
        let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &data) };
    }
}

impl TrayHandle {
    pub fn refresh(self) {
        self.post(TRAY_REFRESH);
    }

    pub fn quit(self) {
        self.post(WM_CLOSE);
    }

    fn post(self, message: u32) {
        let window = HWND(self.0 as *mut _);
        // Fails only while the program is already ending.
        let _ = unsafe { PostMessageW(Some(window), message, WPARAM(0), LPARAM(0)) };
    }
}

impl TrayState {
    fn texts(&self) -> Texts {
        let settings = self.controller.settings();
        Texts::new(Language::choose(settings.language.as_deref()))
    }

    fn show_icon(&self, window: HWND) {
        let mut data = icon_data(window);
        data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        data.uCallbackMessage = TRAY_CLICK;
        data.hIcon = self.icon;
        copy_text(&app_name(), &mut data.szTip);
        // Fails while the taskbar is not ready. It announces itself later.
        let _ = unsafe { Shell_NotifyIconW(NIM_ADD, &data) };
    }

    /// Shows a new notice and the current state.
    fn refresh(&mut self, window: HWND, status: &Status) {
        let is_recording = status.recording_seconds.is_some();
        let notice = status
            .notice
            .as_ref()
            .filter(|notice| notice.id > self.last_notice);
        if notice.is_none() && is_recording == self.was_recording {
            return;
        }
        self.was_recording = is_recording;
        let texts = self.texts();
        let mut data = icon_data(window);
        data.uFlags = NIF_TIP;
        let state = if is_recording {
            texts.get("record.running")
        } else {
            texts.get("record.ready")
        };
        copy_text(&format!("ShadowCut – {state}"), &mut data.szTip);
        if let Some(notice) = notice {
            self.last_notice = notice.id;
            let is_shown = self.show_on_screen(notice, &texts);
            // Windows keeps its notifications, so problems can be read later.
            if !is_shown || notice.kind.is_problem() {
                add_notice(&mut data, notice, &texts, self.icon);
            }
        }
        let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) };
    }
}

impl TrayState {
    /// Returns false if the user does not want that, or if it is not possible.
    fn show_on_screen(&self, notice: &Notice, texts: &Texts) -> bool {
        let title = texts.get(notice.kind.text_key());
        self.controller.settings().show_notices
            && self.overlay.as_ref().is_some_and(|overlay| {
                overlay
                    .show(notice.kind, &title, &short_explanation(notice, texts))
                    .is_ok()
            })
    }
}

/// The reason, the time or the game, whose name the folder of a clip has.
fn short_explanation(notice: &Notice, texts: &Texts) -> String {
    let folder = notice.file.as_deref().and_then(|path| path.parent());
    let game = folder.and_then(|folder| folder.file_name());
    match (&notice.detail, game) {
        (None, Some(game)) if game == DESKTOP => texts.get("clips.desktop"),
        (None, Some(game)) => game.to_string_lossy().into_owned(),
        _ => explanation(notice),
    }
}

/// The reason, the time or the name of the file.
fn explanation(notice: &Notice) -> String {
    let file = notice.file.as_deref().and_then(|path| path.file_name());
    notice
        .detail
        .clone()
        .or_else(|| Some(file?.to_string_lossy().into_owned()))
        // Windows shows nothing without a text.
        .unwrap_or_else(|| "ShadowCut".to_owned())
}

fn add_notice(data: &mut NOTIFYICONDATAW, notice: &Notice, texts: &Texts, icon: HICON) {
    data.uFlags |= NIF_INFO;
    copy_text(&texts.get(notice.kind.text_key()), &mut data.szInfoTitle);
    copy_text(&explanation(notice), &mut data.szInfo);
    data.dwInfoFlags = if notice.kind.is_problem() {
        NIIF_WARNING
    } else {
        data.hBalloonIcon = icon;
        // The sound would end up in the next replay.
        NIIF_USER | NIIF_NOSOUND
    };
}

fn icon_data(window: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: window,
        uID: ICON_ID,
        ..Default::default()
    }
}

/// Copies as much as fits and leaves room for the final NUL.
fn copy_text(text: &str, target: &mut [u16]) {
    let last = target.len() - 1;
    let mut length = 0;
    for c in text.chars() {
        let mut units = [0; 2];
        let units = c.encode_utf16(&mut units);
        if length + units.len() > last {
            break;
        }
        target[length..length + units.len()].copy_from_slice(units);
        length += units.len();
    }
    target[length] = 0;
}

fn show_menu(window: HWND, texts: &Texts, status: &Status) -> windows::core::Result<usize> {
    let record = if status.recording_seconds.is_some() {
        "record.stop"
    } else {
        "record.start"
    };
    let menu = unsafe { CreatePopupMenu() }?;
    let add = |id: usize, key: &str| unsafe {
        AppendMenuW(menu, MF_STRING, id, &HSTRING::from(texts.get(key)))
    };
    add(OPEN, "tray.open")?;
    add(RECORD, record)?;
    if status.replay_running {
        add(SAVE_REPLAY, "settings.hotkey_replay")?;
    }
    unsafe { AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null()) }?;
    add(QUIT, "tray.quit")?;

    let mut position = POINT::default();
    let choice = unsafe {
        GetCursorPos(&mut position)?;
        // Without this, the menu stays open when the user clicks elsewhere.
        let _ = SetForegroundWindow(window);
        TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY,
            position.x,
            position.y,
            None,
            window,
            None,
        )
    };
    unsafe { DestroyMenu(menu) }?;
    Ok(choice.0 as usize)
}

/// Opens the window, which is a program next to this one.
fn open_window() -> std::io::Result<()> {
    let program = std::env::current_exe()?.with_file_name(WINDOW_PROGRAM);
    std::process::Command::new(program).spawn().map(drop)
}

fn with_tray<T>(action: impl FnOnce(&mut TrayState) -> T) -> Option<T> {
    // The tray is busy only if Windows calls back during an action.
    TRAY.with(|tray| tray.try_borrow_mut().ok()?.as_mut().map(action))
}

fn on_click(window: HWND, button: u32) {
    let Some(controller) = with_tray(|tray| Arc::clone(&tray.controller)) else {
        return;
    };
    let choice = match button {
        WM_LBUTTONUP => OPEN,
        WM_RBUTTONUP => {
            let texts = with_tray(|tray| tray.texts());
            texts
                .and_then(|texts| show_menu(window, &texts, &controller.status()).ok())
                .unwrap_or(0)
        }
        _ => 0,
    };
    match choice {
        // Nothing useful can be done here if the program is missing.
        OPEN => drop(open_window()),
        RECORD => drop(std::thread::spawn(move || controller.toggle_recording())),
        SAVE_REPLAY => drop(std::thread::spawn(move || controller.save_replay())),
        QUIT => {
            let _ = unsafe { DestroyWindow(window) };
        }
        _ => {}
    }
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        TRAY_CLICK => on_click(window, lparam.0 as u32),
        TRAY_REFRESH => {
            let controller = with_tray(|tray| Arc::clone(&tray.controller));
            if let Some(controller) = controller {
                let status = controller.status();
                with_tray(|tray| tray.refresh(window, &status));
            }
        }
        WM_CLOSE => {
            let _ = unsafe { DestroyWindow(window) };
        }
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        _ => {
            if let Some(answer) = system_events::answer(window, message, wparam) {
                return answer;
            }
            if with_tray(|tray| tray.taskbar_created) == Some(message) {
                with_tray(|tray| tray.show_icon(window));
            }
            return unsafe { DefWindowProcW(window, message, wparam, lparam) };
        }
    }
    LRESULT(0)
}

#[cfg(test)]
mod tests {
    use super::copy_text;

    #[test]
    fn shortens_long_texts() {
        let mut target = [1u16; 5];
        copy_text("abcdefgh", &mut target);
        assert_eq!(target, [97, 98, 99, 100, 0]);
        // A character of two units is never cut in half.
        copy_text("abc🎮", &mut target);
        assert_eq!(target[3], 0);
    }
}
