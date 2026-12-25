//! Short messages in the corner of the screen, also above games.
//!
//! Windows hides its own notifications while a game fills the screen. This
//! window never takes the focus or a click, and it is not part of recordings.
//! Games in exclusive full screen still cover it.

mod canvas;
mod motion;
mod picture;
mod shapes;
mod text;

use std::cell::RefCell;
use std::time::{Duration, Instant};

use shadowcut_protocol::NoticeKind;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION, GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY,
    MONITORINFO, MonitorFromWindow,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetForegroundWindow, HWND_TOPMOST, KillTimer, RegisterClassW,
    SPI_GETCLIENTAREAANIMATION, SW_HIDE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SetTimer, SetWindowDisplayAffinity, SetWindowPos,
    ShowWindow, SystemParametersInfoW, ULW_ALPHA, UpdateLayeredWindow, WDA_EXCLUDEFROMCAPTURE,
    WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::{BOOL, Result, w};

use motion::{ENTER, LEAVE, Pose};
use picture::{MARGIN, Picture};

/// How long a message stays.
const SHORT: Duration = Duration::from_millis(3_500);
/// Problems take longer to read.
const LONG: Duration = Duration::from_secs(8);
/// Windows rounds this up to its own clock, about 60 times per second.
const FRAME_INTERVAL: u32 = 10;

/// Runs only while something moves.
const FRAME_TIMER: usize = 1;
const STAY_TIMER: usize = 2;

thread_local! {
    /// The message on the screen. Its window lives on this thread.
    static SHOWN: RefCell<Option<Shown>> = const { RefCell::new(None) };
}

struct Shown {
    picture: Picture,
    corner: POINT,
    step: Step,
    since: Instant,
    stay: Duration,
    is_animated: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Entering,
    Resting,
    Leaving,
}

pub struct Overlay {
    window: HWND,
}
impl Overlay {
    pub fn create() -> Result<Self> {
        let instance = unsafe { GetModuleHandleW(None) }?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance.into(),
            lpszClassName: w!("ShadowCutOverlay"),
            ..Default::default()
        };
        unsafe { RegisterClassW(&class) };
        let window = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_NOACTIVATE
                    | WS_EX_TOPMOST
                    | WS_EX_TOOLWINDOW,
                class.lpszClassName,
                w!("ShadowCut"),
                WS_POPUP,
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
        Ok(Self { window })
    }

    /// Shows a message on the monitor that is used, instead of the last one.
    pub fn show(&self, kind: NoticeKind, title: &str, detail: &str) -> Result<()> {
        // Without this, the message would be in the recording.
        unsafe { SetWindowDisplayAffinity(self.window, WDA_EXCLUDEFROMCAPTURE) }?;
        let (corner, scale) = corner()?;
        let mut shown = Shown {
            picture: Picture::new(kind, title, detail, scale)?,
            corner: POINT {
                x: corner.x,
                y: corner.y + (MARGIN * scale).round() as i32,
            },
            step: Step::Entering,
            since: Instant::now(),
            stay: if kind.is_problem() { LONG } else { SHORT },
            is_animated: wants_animations(),
        };
        shown.present(self.window)?;
        unsafe {
            // Another window may have come to the top since the last message.
            SetWindowPos(
                self.window,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )?;
            let _ = KillTimer(Some(self.window), STAY_TIMER);
            SetTimer(Some(self.window), FRAME_TIMER, FRAME_INTERVAL, None);
        }
        SHOWN.set(Some(shown));
        Ok(())
    }
}

impl Shown {
    fn pose(&self) -> Pose {
        match self.step {
            _ if !self.is_animated => Pose::RESTING,
            Step::Entering => Pose::entering(self.since.elapsed()),
            Step::Resting => Pose::RESTING,
            Step::Leaving => Pose::leaving(self.since.elapsed()),
        }
    }

    /// Whether the current movement has ended.
    fn has_arrived(&self) -> bool {
        let time = match self.step {
            Step::Entering => ENTER,
            Step::Resting => return true,
            Step::Leaving => LEAVE,
        };
        !self.is_animated || self.since.elapsed() >= time
    }

    fn enter(&mut self, step: Step) {
        self.step = step;
        self.since = Instant::now();
    }

    fn present(&mut self, window: HWND) -> Result<()> {
        let pose = self.pose();
        self.picture.draw(&pose);
        let canvas = &self.picture.canvas;
        let size = SIZE {
            cx: canvas.width as i32,
            cy: canvas.height as i32,
        };
        let place = POINT {
            x: self.corner.x - size.cx,
            y: self.corner.y,
        };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: (pose.opacity * 255.0).round() as u8,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        unsafe {
            UpdateLayeredWindow(
                window,
                None,
                Some(&place),
                Some(&size),
                Some(canvas.dc),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )
        }
    }
}

/// Draws the next picture of the movement, or ends it.
fn move_on(window: HWND) {
    let is_over = SHOWN.with_borrow_mut(|shown| {
        let Some(message) = shown else {
            return true;
        };
        let has_arrived = message.has_arrived();
        let is_leaving = message.step == Step::Leaving;
        if has_arrived && !is_leaving {
            message.enter(Step::Resting);
            unsafe {
                let _ = KillTimer(Some(window), FRAME_TIMER);
                SetTimer(
                    Some(window),
                    STAY_TIMER,
                    message.stay.as_millis() as u32,
                    None,
                );
            }
        }
        (has_arrived && is_leaving) || message.present(window).is_err()
    });
    if is_over {
        unsafe {
            let _ = KillTimer(Some(window), FRAME_TIMER);
            let _ = KillTimer(Some(window), STAY_TIMER);
            let _ = ShowWindow(window, SW_HIDE);
        }
        SHOWN.set(None);
    }
}

fn leave(window: HWND) {
    SHOWN.with_borrow_mut(|shown| {
        if let Some(message) = shown {
            message.enter(Step::Leaving);
        }
    });
    unsafe {
        let _ = KillTimer(Some(window), STAY_TIMER);
        SetTimer(Some(window), FRAME_TIMER, FRAME_INTERVAL, None);
    }
}

/// Follows the setting of Windows for people who want less movement.
fn wants_animations() -> bool {
    let mut is_on = BOOL::from(true);
    let asked = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(std::ptr::from_mut(&mut is_on).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    asked.is_err() || is_on.as_bool()
}
/// The upper right corner of the monitor with the game, and its scale.
fn corner() -> Result<(POINT, f32)> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let (mut dpi, mut same) = (96, 96);
    unsafe {
        let monitor = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY);
        GetMonitorInfoW(monitor, &mut info).ok()?;
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut same)?;
    }
    let corner = POINT {
        x: info.rcMonitor.right,
        y: info.rcMonitor.top,
    };
    Ok((corner, dpi as f32 / 96.0))
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match (message, wparam.0) {
        (WM_TIMER, FRAME_TIMER) => move_on(window),
        (WM_TIMER, STAY_TIMER) => leave(window),
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
    LRESULT(0)
}
