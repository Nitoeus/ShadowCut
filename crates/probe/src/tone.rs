use std::time::{Duration, Instant};

use anyhow::Result;
use shadowcut_audio::{CHANNELS, SAMPLE_RATE, wave_format};
use shadowcut_platform::ComGuard;
use windows::Win32::Media::Audio::{
    AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, IAudioClient, IAudioRenderClient,
    IMMDeviceEnumerator, MMDeviceEnumerator, eConsole, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};

use crate::helper::{Helper, report_ready};

/// About 40 dB below full volume, so the test is barely audible.
pub const VOLUME: f32 = 0.01;

const BUFFER_DURATION: Duration = Duration::from_millis(200);

/// Sends samples to the default output.
pub struct Speaker {
    client: IAudioClient,
    writer: IAudioRenderClient,
    capacity: u32,
    _com: ComGuard,
}

impl Speaker {
    pub fn open() -> Result<Self> {
        let com = ComGuard::new();
        let devices: IMMDeviceEnumerator =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }?;
        let speaker = unsafe { devices.GetDefaultAudioEndpoint(eRender, eConsole) }?;
        let client: IAudioClient = unsafe { speaker.Activate(CLSCTX_ALL, None) }?;
        let format = wave_format();
        unsafe {
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
                (BUFFER_DURATION.as_nanos() / 100) as i64,
                0,
                &format,
                None,
            )
        }?;
        let writer: IAudioRenderClient = unsafe { client.GetService() }?;
        let capacity = unsafe { client.GetBufferSize() }?;
        unsafe { client.Start() }?;
        Ok(Self {
            client,
            writer,
            capacity,
            _com: com,
        })
    }

    /// Frames that were written but not played yet.
    pub fn queued_frames(&self) -> Result<u32> {
        Ok(unsafe { self.client.GetCurrentPadding() }?)
    }

    /// Writes `frames` samples, the same on every channel.
    pub fn write(&self, frames: u32, mut sample: impl FnMut() -> f32) -> Result<()> {
        if frames == 0 {
            return Ok(());
        }
        let buffer = unsafe { self.writer.GetBuffer(frames) }?.cast::<f32>();
        // SAFETY: Windows lends room for `frames` frames in the requested format.
        let samples = unsafe {
            std::slice::from_raw_parts_mut(buffer, frames as usize * usize::from(CHANNELS))
        };
        for frame in samples.chunks_exact_mut(usize::from(CHANNELS)) {
            frame.fill(sample());
        }
        unsafe { self.writer.ReleaseBuffer(frames, 0) }?;
        Ok(())
    }
}

/// Plays a quiet tone on the default output.
pub fn play(frequency: u32, duration: Duration) -> Result<()> {
    let speaker = Speaker::open()?;
    let step = f64::from(frequency) * std::f64::consts::TAU / f64::from(SAMPLE_RATE);
    let mut position = 0u64;
    report_ready();
    let started = Instant::now();
    while started.elapsed() < duration {
        let free = speaker.capacity - speaker.queued_frames()?;
        speaker.write(free, || {
            position += 1;
            (position as f64 * step).sin() as f32 * VOLUME
        })?;
        std::thread::sleep(BUFFER_DURATION / 4);
    }
    Ok(())
}
/// Plays a tone from a separate process, standing in for a game or a chat app.
pub fn spawn(frequency: u32, duration: Duration) -> Result<Helper> {
    Helper::spawn(&[
        "tone",
        &frequency.to_string(),
        &duration.as_secs().to_string(),
    ])
}

/// Measures how loud one frequency is, relative to `VOLUME`, in decibels.
pub fn level_db(stereo: &[f32], frequency: u32) -> f64 {
    let step = f64::from(frequency) * std::f64::consts::TAU / f64::from(SAMPLE_RATE);
    let (mut re, mut im, mut frames) = (0.0, 0.0, 0u32);
    for (index, frame) in stereo.chunks_exact(usize::from(CHANNELS)).enumerate() {
        let angle = index as f64 * step;
        re += f64::from(frame[0]) * angle.cos();
        im += f64::from(frame[0]) * angle.sin();
        frames += 1;
    }
    let amplitude = 2.0 * re.hypot(im) / f64::from(frames.max(1));
    20.0 * (amplitude / f64::from(VOLUME)).max(1e-6).log10()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_only_the_requested_frequency() {
        let step = 440.0 * std::f64::consts::TAU / f64::from(SAMPLE_RATE);
        let tone: Vec<f32> = (0..SAMPLE_RATE)
            .flat_map(|i| [(f64::from(i) * step).sin() as f32 * VOLUME; 2])
            .collect();
        assert!(level_db(&tone, 440).abs() < 0.1);
        assert!(level_db(&tone, 1000) < -60.0);
    }
}
