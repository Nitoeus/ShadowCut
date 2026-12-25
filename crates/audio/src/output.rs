use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::thread::JoinHandle;
use std::time::Duration;

use shadowcut_platform::{ComGuard, During, time_since_boot};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Media::Audio::{
    AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
    AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, IAudioClient,
    IAudioClock, IAudioRenderClient,
};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::core::Owned;

use crate::activation::speaker_client;
use crate::error::{AudioError, Result};
use crate::format::{CHANNELS, SAMPLE_RATE, wave_format};
use crate::priority::AudioPriority;
use crate::sound_queue::SoundQueue;

const STEREO: usize = CHANNELS as usize;
/// Room for the device. Only [`DEVICE_AHEAD`] of it is used.
const BUFFER_DURATION: Duration = Duration::from_millis(120);
/// What the device has cannot be changed anymore, so this is how late a change
/// is heard. Windows takes a packet every 10 ms.
const DEVICE_AHEAD: u32 = SAMPLE_RATE * 40 / 1000;
/// How many samples are made at once.
const BLOCK: usize = SAMPLE_RATE as usize * STEREO / 100;
/// Longest wait for Windows before checking whether to stop.
const WAIT_LIMIT_MS: u32 = 100;
/// Longest wait for the first samples.
const START_PATIENCE: Duration = Duration::from_millis(200);

/// Plays sound on the default device until dropped.
///
/// One thread makes the sound, and another one brings it to the device in time.
pub struct AudioOutput {
    queue: Arc<SoundQueue>,
    clock: Arc<Mutex<OutputClock>>,
    maker: Option<JoinHandle<()>>,
    player: Option<JoinHandle<()>>,
}

impl AudioOutput {
    /// Starts playing. `fill` must overwrite everything it receives with
    /// interleaved stereo samples. It is also told whether they are the first
    /// ones since the start or a restart.
    pub fn start<F>(fill: F) -> Result<Self>
    where
        F: FnMut(&mut [f32], bool) + Send + 'static,
    {
        let queue = Arc::new(SoundQueue::default());
        let clock = Arc::new(Mutex::new(OutputClock::default()));
        let (source, shared_clock) = (Arc::clone(&queue), Arc::clone(&clock));
        let (opened, is_open) = mpsc::channel();
        let player = std::thread::spawn(move || {
            let _com = ComGuard::new();
            let _priority = AudioPriority::new();
            match Playback::open() {
                Ok(playback) => {
                    // The receiver waits for exactly this message.
                    let _ = opened.send(Ok(()));
                    // Fails when the device disappears, which ends this output.
                    let _ = playback.run(&source, &shared_clock);
                }
                Err(error) => {
                    let _ = opened.send(Err(error));
                }
            }
            source.close();
        });
        is_open.recv().map_err(|_| AudioError::ThreadStopped)??;
        let target = Arc::clone(&queue);
        let maker = std::thread::spawn(move || make_sound(&target, fill));
        Ok(Self {
            queue,
            clock,
            maker: Some(maker),
            player: Some(player),
        })
    }

    /// How much was heard since the start or the last restart.
    pub fn played(&self) -> Duration {
        let Some(began_at) = self.queue.began_at() else {
            return Duration::ZERO;
        };
        let clock = *self.clock.lock().unwrap_or_else(PoisonError::into_inner);
        let before = Duration::from_secs_f64(began_at as f64 / f64::from(SAMPLE_RATE));
        clock.played_at(time_since_boot()).saturating_sub(before)
    }

    /// Forgets what was not heard yet and asks for new sound. Much quicker than
    /// another output, and does not crackle.
    pub fn restart(&self) {
        self.queue.restart();
    }

    /// Turns false when the device is unplugged.
    pub fn is_running(&self) -> bool {
        self.player
            .as_ref()
            .is_some_and(|thread| !thread.is_finished())
    }
}

impl Drop for AudioOutput {
    fn drop(&mut self) {
        self.queue.close();
        // `fill` must not run anymore. The other thread ends by itself after
        // the last sound, which nobody has to wait for. A panic was already
        // reported by the thread itself.
        let _ = self.maker.take().map(JoinHandle::join);
    }
}

/// Keeps the queue full until it is closed.
fn make_sound(queue: &SoundQueue, mut fill: impl FnMut(&mut [f32], bool)) {
    let mut last_round = None;
    let mut samples = [0.0; BLOCK];
    while let Some(round) = queue.wait_for_room() {
        fill(&mut samples, last_round != Some(round));
        last_round = Some(round);
        queue.push(round, &samples);
    }
}

/// What the device last said about its position.
#[derive(Clone, Copy, Default)]
struct OutputClock {
    played: Duration,
    /// Time since boot when that was true.
    measured_at: Duration,
}

impl OutputClock {
    /// The device only reports now and then, so time is added in between.
    fn played_at(self, now: Duration) -> Duration {
        if self.played.is_zero() {
            return Duration::ZERO;
        }
        let since = now.saturating_sub(self.measured_at);
        self.played + since.min(BUFFER_DURATION)
    }
}

struct Playback {
    client: IAudioClient,
    writer: IAudioRenderClient,
    clock: IAudioClock,
    /// Clock ticks per second.
    frequency: u64,
    has_space: Owned<HANDLE>,
}

impl Playback {
    fn open() -> Result<Self> {
        let client = speaker_client()?;
        let format = wave_format();
        unsafe {
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                    | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY
                    | AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
                (BUFFER_DURATION.as_nanos() / 100) as i64,
                0,
                &format,
                None,
            )
        }
        .during("configure the sound output")?;
        // SAFETY: the new handle has no other owner.
        let has_space = unsafe { CreateEventW(None, false, false, None).map(|e| Owned::new(e)) }
            .during("prepare the sound output")?;
        unsafe { client.SetEventHandle(*has_space) }.during("prepare the sound output")?;
        let clock: IAudioClock =
            unsafe { client.GetService() }.during("prepare the sound output")?;
        Ok(Self {
            writer: unsafe { client.GetService() }.during("prepare the sound output")?,
            frequency: unsafe { clock.GetFrequency() }.during("prepare the sound output")?,
            clock,
            client,
            has_space,
        })
    }

    /// Plays until the queue is closed and its last samples were heard.
    fn run(&self, queue: &SoundQueue, clock: &Mutex<OutputClock>) -> windows::core::Result<()> {
        // Starting with something to play avoids a gap right at the beginning.
        queue.wait_for_start(START_PATIENCE);
        self.write_available(queue)?;
        unsafe { self.client.Start() }?;
        loop {
            // Writing after a timeout is harmless, so the reason does not matter.
            unsafe { WaitForSingleObject(*self.has_space, WAIT_LIMIT_MS) };
            *clock.lock().unwrap_or_else(PoisonError::into_inner) = self.position()?;
            let waiting = self.write_available(queue)?;
            if waiting == 0 && queue.is_closed() {
                return Ok(());
            }
        }
    }

    fn position(&self) -> windows::core::Result<OutputClock> {
        let (mut position, mut measured_at) = (0, 0);
        unsafe {
            self.clock
                .GetPosition(&mut position, Some(&mut measured_at))
        }?;
        Ok(OutputClock {
            played: Duration::from_secs_f64(position as f64 / self.frequency as f64),
            measured_at: Duration::from_nanos(measured_at * 100),
        })
    }

    /// Returns how many frames the device has now.
    fn write_available(&self, queue: &SoundQueue) -> windows::core::Result<u32> {
        let waiting = unsafe { self.client.GetCurrentPadding() }?;
        let frames = queue.available(DEVICE_AHEAD.saturating_sub(waiting) as usize);
        if frames == 0 {
            return Ok(waiting);
        }
        let length = frames * STEREO;
        // SAFETY: the buffer has space for `frames` frames in the requested
        // format until it is released below.
        unsafe {
            let data = self.writer.GetBuffer(frames as u32)?.cast::<f32>();
            data.write_bytes(0, length);
            queue.take(std::slice::from_raw_parts_mut(data, length));
            self.writer.ReleaseBuffer(frames as u32, 0)?;
        }
        Ok(waiting + frames as u32)
    }
}

impl Drop for Playback {
    fn drop(&mut self) {
        // Fails only if the device is already gone.
        let _ = unsafe { self.client.Stop() };
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_the_time_since_the_last_report() {
        let clock = OutputClock {
            played: Duration::from_millis(500),
            measured_at: Duration::from_secs(10),
        };
        let at = |millis| clock.played_at(Duration::from_millis(millis));
        assert_eq!(at(10_020), Duration::from_millis(520));
        // Reports may be newer than the caller's clock, or stop entirely.
        assert_eq!(at(9_990), Duration::from_millis(500));
        assert_eq!(at(20_000), Duration::from_millis(620));
    }

    #[test]
    fn waits_until_the_device_starts() {
        let clock = OutputClock::default();
        assert_eq!(clock.played_at(Duration::from_secs(5)), Duration::ZERO);
    }
}
