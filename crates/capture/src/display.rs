use std::time::Duration;

use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIAdapter1, IDXGIFactory1};
use windows::Win32::Graphics::Gdi::{
    DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplaySettingsW, HMONITOR,
};
use windows::core::PCWSTR;

use shadowcut_platform::During;

use crate::error::Result;
use crate::pacing::{EVERY_FRAME, min_update_interval};

/// A connected monitor and the GPU that drives it.
#[derive(Clone, Debug)]
pub struct Display {
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub refresh_hz: u32,
    /// Whether Windows composes the desktop in step with this monitor.
    sets_the_pace: bool,
    pub(crate) monitor: HMONITOR,
    pub(crate) adapter: IDXGIAdapter1,
}

// SAFETY: monitor handles are valid on every thread of the desktop session, and
// DXGI adapters are free-threaded.
unsafe impl Send for Display {}

impl Display {
    /// Windows places the primary monitor at the desktop origin.
    pub fn is_primary(&self) -> bool {
        self.x == 0 && self.y == 0
    }

    /// How long Windows should wait between two frames when recording at `fps`.
    ///
    /// Frames of the other monitors arrive on the clock of the pacing monitor. An
    /// interval based on their own refresh rate would lose frames.
    pub fn min_update_interval(&self, fps: u32) -> Duration {
        if self.sets_the_pace {
            min_update_interval(self.refresh_hz, fps)
        } else {
            EVERY_FRAME
        }
    }

    /// Lists the monitors attached to the desktop, the primary one first.
    pub fn all() -> Result<Vec<Self>> {
        let factory: IDXGIFactory1 =
            unsafe { CreateDXGIFactory1() }.during("list graphics cards")?;
        let mut displays = Vec::new();

        // Both enumerations end with DXGI_ERROR_NOT_FOUND.
        for adapter_index in 0.. {
            let Ok(adapter) = (unsafe { factory.EnumAdapters1(adapter_index) }) else {
                break;
            };
            for output_index in 0.. {
                let Ok(output) = (unsafe { adapter.EnumOutputs(output_index) }) else {
                    break;
                };
                let desc = unsafe { output.GetDesc() }.during("read monitor details")?;
                let area = desc.DesktopCoordinates;
                let mode = current_mode(&desc.DeviceName);
                displays.push(Self {
                    name: utf16_until_nul(&desc.DeviceName),
                    x: area.left,
                    y: area.top,
                    // The desktop area shrinks with display scaling, the mode does not.
                    width: mode.dmPelsWidth,
                    height: mode.dmPelsHeight,
                    refresh_hz: refresh_rate(&mode),
                    sets_the_pace: false,
                    monitor: desc.Monitor,
                    adapter: adapter.clone(),
                });
            }
        }

        displays.sort_by_key(|display| !display.is_primary());
        let fastest = displays.iter().map(|display| display.refresh_hz).max();
        if let Some(primary) = displays.first_mut() {
            primary.sets_the_pace = Some(primary.refresh_hz) == fastest;
        }
        Ok(displays)
    }
}

/// Reads the active display mode. It stays zeroed if the monitor was just unplugged.
fn current_mode(device_name: &[u16]) -> DEVMODEW {
    let mut mode = DEVMODEW {
        dmSize: size_of::<DEVMODEW>() as u16,
        ..Default::default()
    };
    let _ = unsafe {
        EnumDisplaySettingsW(
            PCWSTR(device_name.as_ptr()),
            ENUM_CURRENT_SETTINGS,
            &mut mode,
        )
    };
    mode
}

/// Windows reports 0 or 1 when the driver uses its default rate.
fn refresh_rate(mode: &DEVMODEW) -> u32 {
    const FALLBACK_HZ: u32 = 60;
    match mode.dmDisplayFrequency {
        0 | 1 => FALLBACK_HZ,
        hz => hz,
    }
}

fn utf16_until_nul(text: &[u16]) -> String {
    let end = text.iter().position(|&c| c == 0).unwrap_or(text.len());
    String::from_utf16_lossy(&text[..end])
}

#[cfg(test)]
mod tests {
    use super::utf16_until_nul;

    #[test]
    fn stops_at_the_first_nul() {
        let text: Vec<u16> = "DISPLAY1\0junk".encode_utf16().collect();
        assert_eq!(utf16_until_nul(&text), "DISPLAY1");
    }

    #[test]
    fn keeps_text_without_a_nul() {
        let text: Vec<u16> = "DISPLAY1".encode_utf16().collect();
        assert_eq!(utf16_until_nul(&text), "DISPLAY1");
    }
}
