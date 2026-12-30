use shadowcut_platform::{ComGuard, During};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Media::Audio::{
    DEVICE_STATE_ACTIVE, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, eCapture, eConsole,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree, STGM_READ};
use windows::core::HSTRING;

use crate::error::Result;

/// A connected microphone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Microphone {
    /// Windows' name for exactly this device, which stays the same.
    pub id: String,
    /// The name that Windows shows.
    pub name: String,
}

/// Lists the microphones that can be recorded now, by name.
pub fn list_microphones() -> Result<Vec<Microphone>> {
    let _com = ComGuard::new();
    let devices = unsafe { enumerator()?.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE) }
        .during("list microphones")?;
    let mut microphones = Vec::new();
    for index in 0..unsafe { devices.GetCount() }.during("count microphones")? {
        // A device can be unplugged while it is being listed.
        if let Ok(microphone) = unsafe { devices.Item(index) }.and_then(|device| describe(&device))
        {
            microphones.push(microphone);
        }
    }
    microphones.sort_by_key(|microphone| microphone.name.to_lowercase());
    Ok(microphones)
}

/// One that Windows does not know anymore counts as not connected.
pub fn is_microphone_connected(id: &str) -> bool {
    let _com = ComGuard::new();
    enumerator().is_ok_and(|devices| {
        unsafe { devices.GetDevice(&HSTRING::from(id)) }
            .and_then(|device| unsafe { device.GetState() })
            .is_ok_and(|state| state == DEVICE_STATE_ACTIVE)
    })
}

/// The id of the microphone that Windows uses unless a program chooses one.
/// `None` if there is no microphone, or for a moment while devices change.
pub fn default_microphone() -> Option<String> {
    let _com = ComGuard::new();
    let devices = enumerator().ok()?;
    let device = unsafe { devices.GetDefaultAudioEndpoint(eCapture, eConsole) };
    device.and_then(|device| id_of(&device)).ok()
}

pub(crate) fn enumerator() -> Result<IMMDeviceEnumerator> {
    Ok(
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
            .during("list audio devices")?,
    )
}

fn describe(device: &IMMDevice) -> windows::core::Result<Microphone> {
    let properties = unsafe { device.OpenPropertyStore(STGM_READ) }?;
    let name = unsafe { properties.GetValue(&PKEY_Device_FriendlyName) }?.to_string();
    let id = id_of(device)?;
    Ok(Microphone { id, name })
}

fn id_of(device: &IMMDevice) -> windows::core::Result<String> {
    let text = unsafe { device.GetId() }?;
    // SAFETY: Windows returned a text that ends with a zero and is freed once.
    let id = unsafe { text.to_string() };
    unsafe { CoTaskMemFree(Some(text.as_ptr().cast())) };
    Ok(id?)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::{AudioSource, AudioStream};

    #[test]
    fn unknown_microphones_are_not_connected() {
        assert!(!is_microphone_connected(""));
        assert!(!is_microphone_connected("{0.0.1.00000000}.{unknown}"));
    }

    #[test]
    fn listed_microphones_are_connected() {
        // Computers without any have an empty list.
        for microphone in list_microphones().unwrap_or_default() {
            assert!(!microphone.name.is_empty());
            assert!(is_microphone_connected(&microphone.id));
        }
    }

    #[test]
    fn the_default_microphone_is_connected() {
        // Computers without any have no default one either.
        if let Some(id) = default_microphone() {
            assert!(is_microphone_connected(&id));
        }
    }

    /// Only counts what arrives, without looking at or keeping it.
    #[test]
    #[ignore = "opens every connected microphone for a moment"]
    fn every_microphone_can_be_recorded() {
        let microphones = list_microphones().unwrap();
        println!("{} microphones", microphones.len());
        for microphone in microphones {
            let id = Some(microphone.id);
            let (arrived, arrives) = std::sync::mpsc::channel();
            let _stream = AudioStream::start(AudioSource::Microphone { id }, move |chunk| {
                // Nobody waits anymore after the first one.
                let _ = arrived.send(chunk.samples.len());
            })
            .unwrap();
            assert!(arrives.recv_timeout(Duration::from_secs(3)).unwrap() > 0);
        }
    }
}
