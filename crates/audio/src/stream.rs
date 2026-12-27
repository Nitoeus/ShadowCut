use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::Duration;

use shadowcut_platform::{ComGuard, During};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Media::Audio::{
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR, AUDCLNT_SHAREMODE_SHARED,
    AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
    AUDCLNT_STREAMFLAGS_LOOPBACK, AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, IAudioCaptureClient,
    IAudioClient,
};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::core::Owned;

use crate::activation::{microphone_client, process_client};
use crate::error::{AudioError, Result};
use crate::format::{CHANNELS, wave_format};
use crate::priority::AudioPriority;

/// Windows ignores this for application sound and only keeps a few packets of
/// 10 ms, so every packet must be read as soon as it is announced.
const BUFFER_DURATION: Duration = Duration::from_millis(400);
/// Longest wait for a packet before checking whether to stop.
const WAIT_LIMIT_MS: u32 = 100;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AudioSource {
    App {
        process_id: u32,
    },
    /// The one with this id, or the default one of Windows.
    Microphone {
        id: Option<String>,
    },
}

/// Interleaved stereo samples.
pub struct AudioChunk<'a> {
    pub samples: &'a [f32],
    /// Time since boot of the first sample, on the same clock as video frames.
    pub timestamp: Option<Duration>,
}

/// Captures one source on its own thread until dropped.
pub struct AudioStream {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl AudioStream {
    /// Starts capturing. Returns once sound is flowing or opening it failed.
    pub fn start<F>(source: AudioSource, on_chunk: F) -> Result<Self>
    where
        F: FnMut(AudioChunk<'_>) + Send + 'static,
    {
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        let (opened, is_open) = mpsc::channel();
        let thread = std::thread::spawn(move || {
            let _com = ComGuard::new();
            let _priority = AudioPriority::new();
            match Capture::open(source) {
                Ok(capture) => {
                    // The receiver waits for exactly this message.
                    let _ = opened.send(Ok(()));
                    capture.run(&stopped, on_chunk);
                }
                Err(error) => {
                    let _ = opened.send(Err(error));
                }
            }
        });
        is_open.recv().map_err(|_| AudioError::ThreadStopped)??;
        Ok(Self {
            stop,
            thread: Some(thread),
        })
    }

    /// Turns false when the app exits or the device is unplugged.
    pub fn is_running(&self) -> bool {
        self.thread
            .as_ref()
            .is_some_and(|thread| !thread.is_finished())
    }
}

impl Drop for AudioStream {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            // A panic was already reported by the thread itself.
            let _ = thread.join();
        }
    }
}

struct Capture {
    client: IAudioClient,
    reader: IAudioCaptureClient,
    packet_ready: Owned<HANDLE>,
}

impl Capture {
    fn open(source: AudioSource) -> Result<Self> {
        let (client, source_flags) = match source {
            AudioSource::App { process_id } => {
                (process_client(process_id)?, AUDCLNT_STREAMFLAGS_LOOPBACK)
            }
            AudioSource::Microphone { id } => (
                microphone_client(id.as_deref())?,
                AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
            ),
        };
        let format = wave_format();
        unsafe {
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                source_flags
                    | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                    | AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
                (BUFFER_DURATION.as_nanos() / 100) as i64,
                0,
                &format,
                None,
            )
        }
        .during("configure the audio stream")?;
        // SAFETY: the new handle has no other owner.
        let packet_ready = unsafe { CreateEventW(None, false, false, None).map(|e| Owned::new(e)) }
            .during("prepare the audio stream")?;
        unsafe { client.SetEventHandle(*packet_ready) }.during("prepare the audio stream")?;
        let reader = unsafe { client.GetService() }.during("read from the audio stream")?;
        unsafe { client.Start() }.during("start the audio stream")?;
        Ok(Self {
            client,
            reader,
            packet_ready,
        })
    }

    fn run<F: FnMut(AudioChunk<'_>)>(&self, stopped: &AtomicBool, mut on_chunk: F) {
        let mut silence = Vec::new();
        while !stopped.load(Ordering::Relaxed) {
            // Reading after a timeout is harmless, so the reason does not matter.
            unsafe { WaitForSingleObject(*self.packet_ready, WAIT_LIMIT_MS) };
            // Fails when the device disappears, which ends this stream.
            if self.read_available(&mut silence, &mut on_chunk).is_err() {
                break;
            }
        }
    }

    fn read_available<F: FnMut(AudioChunk<'_>)>(
        &self,
        silence: &mut Vec<f32>,
        on_chunk: &mut F,
    ) -> windows::core::Result<()> {
        while unsafe { self.reader.GetNextPacketSize() }? > 0 {
            let mut data = std::ptr::null_mut();
            let (mut frames, mut flags, mut position) = (0, 0, 0);
            unsafe {
                self.reader.GetBuffer(
                    &mut data,
                    &mut frames,
                    &mut flags,
                    None,
                    Some(&mut position),
                )
            }?;
            let length = frames as usize * usize::from(CHANNELS);
            let has_flag = |flag: i32| flags & flag as u32 != 0;
            let samples = if data.is_null() || has_flag(AUDCLNT_BUFFERFLAGS_SILENT.0) {
                silence.resize(length, 0.0);
                &silence[..]
            } else {
                // SAFETY: the buffer holds `frames` frames in the requested
                // format until it is released below.
                unsafe { std::slice::from_raw_parts(data.cast::<f32>(), length) }
            };
            let timestamp = (!has_flag(AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR.0))
                .then(|| Duration::from_nanos(position * 100));
            on_chunk(AudioChunk { samples, timestamp });
            unsafe { self.reader.ReleaseBuffer(frames) }?;
        }
        Ok(())
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        // Fails only if the device is already gone.
        let _ = unsafe { self.client.Stop() };
    }
}
