use std::time::{Duration, Instant};

use anyhow::Result;
use shadowcut_audio::SAMPLE_RATE;
use shadowcut_capture::{Display, GpuDevice};
use shadowcut_engine::{AudioTrack, TrackSource};

use crate::helper::{Helper, report_ready};
use crate::record_test::RecordTest;
use crate::recorder::{Recorder, RecordingSettings};
use crate::tone::{Speaker, VOLUME};
use crate::window::TestWindow;

const FREQUENCY: u32 = 1000;
const PERIOD: Duration = Duration::from_secs(1);
const FLASH: Duration = Duration::from_millis(200);
/// Sound queued ahead, which limits how late a beep can start.
const QUEUED_SOUND: Duration = Duration::from_millis(20);
/// The flashes end by themselves after this time, even if the test crashed.
const LONGEST_TEST: Duration = Duration::from_secs(60);

/// Flashes a window and beeps at the same moment, once per second.
pub fn flash(display: &Display) -> Result<()> {
    let gpu = GpuDevice::for_display(display)?;
    let window = TestWindow::open(&gpu, display)?;
    let speaker = Speaker::open()?;
    let queued = (SAMPLE_RATE as f32 * QUEUED_SOUND.as_secs_f32()) as u32;
    let step = FREQUENCY as f32 * std::f32::consts::TAU / SAMPLE_RATE as f32;
    let mut phase = 0.0f32;
    report_ready();
    let started = Instant::now();
    while started.elapsed() < LONGEST_TEST {
        let position = started.elapsed().as_nanos() % PERIOD.as_nanos();
        let flashing = position < FLASH.as_nanos();
        let missing = queued.saturating_sub(speaker.queued_frames()?);
        speaker.write(missing, || {
            phase = (phase + step) % std::f32::consts::TAU;
            if flashing { phase.sin() * VOLUME } else { 0.0 }
        })?;
        window.show(&gpu, if flashing { 0.9 } else { 0.0 }, true)?;
    }
    Ok(())
}

/// Records the flashes, so the file shows whether sound and picture match.
pub fn run(test: &RecordTest) -> Result<()> {
    let flashes = Helper::spawn(&["flash", &test.display_index.to_string()])?;
    let settings = RecordingSettings {
        output: test.output.clone(),
        video: test.video,
        tracks: vec![AudioTrack {
            name: "Beep".to_owned(),
            source: TrackSource::Processes(vec![flashes.process_id()]),
        }],
        show_cursor: false,
    };
    let recorder = Recorder::start(&test.display, &settings)?;
    std::thread::sleep(test.duration);
    recorder.stop()
}
