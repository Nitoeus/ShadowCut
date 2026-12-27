use std::mem::ManuallyDrop;
use std::sync::mpsc;
use std::time::Duration;

use shadowcut_platform::During;
use windows::Win32::Media::Audio::{
    AUDIOCLIENT_ACTIVATION_PARAMS, AUDIOCLIENT_ACTIVATION_PARAMS_0,
    AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK, AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS,
    ActivateAudioInterfaceAsync, IActivateAudioInterfaceAsyncOperation,
    IActivateAudioInterfaceCompletionHandler, IActivateAudioInterfaceCompletionHandler_Impl,
    IAudioClient, IMMDevice, PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
    VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, eCapture, eConsole, eRender,
};
use windows::Win32::System::Com::StructuredStorage::{
    PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0,
};
use windows::Win32::System::Com::{BLOB, CLSCTX_ALL};
use windows::Win32::System::Variant::VT_BLOB;
use windows::core::{HRESULT, HSTRING, IUnknown, Interface, Ref, implement};

use crate::error::{AudioError, Result};
use crate::microphones::enumerator;

const ACTIVATION_TIMEOUT: Duration = Duration::from_secs(5);

/// Opens the sound of one process and its children, without anything else.
pub(crate) fn process_client(process_id: u32) -> Result<IAudioClient> {
    let mut params = AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
            ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                TargetProcessId: process_id,
                ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
            },
        },
    };
    let variant = blob_variant(&mut params);

    let (done, is_done) = mpsc::channel();
    let handler: IActivateAudioInterfaceCompletionHandler = ActivationDone(done).into();
    let operation = unsafe {
        ActivateAudioInterfaceAsync(
            VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
            &IAudioClient::IID,
            Some(&*variant),
            &handler,
        )
    }
    .during("request the application's sound")?;
    is_done
        .recv_timeout(ACTIVATION_TIMEOUT)
        .map_err(|_| AudioError::ActivationTimeout)?;

    let mut result = HRESULT(0);
    let mut client: Option<IUnknown> = None;
    unsafe { operation.GetActivateResult(&mut result, &mut client) }
        .and_then(|()| result.ok())
        .during("open the application's sound")?;
    let client = client.ok_or(AudioError::ActivationTimeout)?;
    Ok(client.cast().during("use the application's sound")?)
}

/// Opens the microphone with this id, or the default one.
pub(crate) fn microphone_client(id: Option<&str>) -> Result<IAudioClient> {
    let devices = enumerator()?;
    let device = match id {
        Some(id) => unsafe { devices.GetDevice(&HSTRING::from(id)) },
        None => unsafe { devices.GetDefaultAudioEndpoint(eCapture, eConsole) },
    };
    client(device, "open the microphone")
}

/// Opens the default speakers or headphones.
pub(crate) fn speaker_client() -> Result<IAudioClient> {
    let device = unsafe { enumerator()?.GetDefaultAudioEndpoint(eRender, eConsole) };
    client(device, "open the sound output")
}

fn client(device: windows::core::Result<IMMDevice>, action: &'static str) -> Result<IAudioClient> {
    let client = device.and_then(|device| unsafe { device.Activate(CLSCTX_ALL, None) });
    Ok(client.during(action)?)
}

/// Wraps the parameters without copying, so they must outlive the variant.
///
/// Dropping a `PROPVARIANT` frees the memory it points to. That memory belongs
/// to the caller here, so the variant must never be dropped.
fn blob_variant(params: &mut AUDIOCLIENT_ACTIVATION_PARAMS) -> ManuallyDrop<PROPVARIANT> {
    ManuallyDrop::new(PROPVARIANT {
        Anonymous: PROPVARIANT_0 {
            Anonymous: ManuallyDrop::new(PROPVARIANT_0_0 {
                vt: VT_BLOB,
                Anonymous: PROPVARIANT_0_0_0 {
                    blob: BLOB {
                        cbSize: size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>() as u32,
                        pBlobData: std::ptr::from_mut(params).cast(),
                    },
                },
                ..Default::default()
            }),
        },
    })
}

#[implement(IActivateAudioInterfaceCompletionHandler)]
struct ActivationDone(mpsc::Sender<()>);

impl IActivateAudioInterfaceCompletionHandler_Impl for ActivationDone_Impl {
    fn ActivateCompleted(
        &self,
        _operation: Ref<IActivateAudioInterfaceAsyncOperation>,
    ) -> windows::core::Result<()> {
        // The receiver is gone if activation already timed out.
        let _ = self.0.send(());
        Ok(())
    }
}
