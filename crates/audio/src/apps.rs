use shadowcut_platform::{ComGuard, During, process_name};
use windows::Win32::Media::Audio::{
    DEVICE_STATE_ACTIVE, IAudioSessionControl2, IAudioSessionManager2, IMMDevice,
    IMMDeviceEnumerator, MMDeviceEnumerator, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::core::Interface;

use crate::error::Result;

/// An application that has opened a sound output.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioApp {
    pub process_id: u32,
    /// Program name without its extension, such as `Discord`.
    pub name: String,
}

/// Lists the apps with a sound output on any connected device.
pub fn list_audio_apps() -> Result<Vec<AudioApp>> {
    let _com = ComGuard::new();
    let enumerator: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
            .during("list audio devices")?;
    let devices = unsafe { enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) }
        .during("list audio outputs")?;

    let mut process_ids = Vec::new();
    for index in 0..unsafe { devices.GetCount() }.during("count audio outputs")? {
        // A device can be unplugged while it is being listed.
        let Ok(device) = (unsafe { devices.Item(index) }) else {
            continue;
        };
        process_ids.extend(processes_playing_on(&device).unwrap_or_default());
    }
    process_ids.sort_unstable();
    process_ids.dedup();

    Ok(process_ids
        .into_iter()
        .filter_map(|process_id| {
            Some(AudioApp {
                process_id,
                name: process_name(process_id)?,
            })
        })
        .collect())
}

fn processes_playing_on(device: &IMMDevice) -> windows::core::Result<Vec<u32>> {
    let manager: IAudioSessionManager2 = unsafe { device.Activate(CLSCTX_ALL, None) }?;
    let sessions = unsafe { manager.GetSessionEnumerator() }?;
    let mut process_ids = Vec::new();
    for index in 0..unsafe { sessions.GetCount() }? {
        let session: IAudioSessionControl2 = unsafe { sessions.GetSession(index) }?.cast()?;
        // Process 0 stands for Windows' own notification sounds.
        match unsafe { session.GetProcessId() } {
            Ok(process_id) if process_id != 0 => process_ids.push(process_id),
            _ => {}
        }
    }
    Ok(process_ids)
}
