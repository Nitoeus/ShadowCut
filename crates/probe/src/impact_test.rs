use anyhow::{Context, Result, bail};
use shadowcut_capture::{CaptureOptions, CaptureSession, GpuDevice};
use shadowcut_media::{ColorConverter, GpuFramePool};

use crate::helper::Helper;
use crate::load;
use crate::record_test::RecordTest;
use crate::recorder::{Recorder, RecordingSettings};

/// Each round compares neighboring phases, so slow drift cancels out.
const ROUNDS: usize = 5;
/// Quarter-second readings per phase. The first ones cover the transition.
const SETTLING_READINGS: usize = 2;
const READINGS: usize = 5;

/// How much of the recording pipeline runs during the test.
#[derive(Clone, Copy, Debug)]
pub enum Workload {
    /// Nothing at all, which shows how noisy the measurement is.
    Nothing,
    Capture,
    /// Capture and color conversion, without encoding.
    Conversion,
    Recording,
}

impl Workload {
    pub fn parse(name: &str) -> Result<Self> {
        match name {
            "nothing" => Ok(Self::Nothing),
            "capture" => Ok(Self::Capture),
            "conversion" => Ok(Self::Conversion),
            "recording" => Ok(Self::Recording),
            _ => bail!("'{name}' is not nothing, capture, conversion or recording"),
        }
    }

    pub fn start(self, test: &RecordTest) -> Result<Running> {
        Ok(match self {
            Self::Nothing => Running::Nothing,
            Self::Capture => {
                let gpu = GpuDevice::for_display(&test.display)?;
                let options = capture_options(test);
                let session = CaptureSession::start(&gpu, &test.display, options, |_| {})?;
                Running::Capture(session)
            }
            Self::Conversion => {
                let gpu = GpuDevice::for_display(&test.display)?;
                let (width, height) = (test.video.width, test.video.height);
                let pool = GpuFramePool::new(&gpu.device, width, height)?;
                let mut converter = ColorConverter::new(&gpu.device, &gpu.context, width, height)?;
                let options = capture_options(test);
                let session = CaptureSession::start(&gpu, &test.display, options, move |frame| {
                    // A failure would show up as an unusually low cost.
                    if let Ok(converted) = pool.acquire() {
                        let _ = converter.convert(&frame.texture, &converted);
                        converter.submit();
                    }
                })?;
                Running::Capture(session)
            }
            Self::Recording => {
                let settings = RecordingSettings {
                    output: test.output.clone(),
                    video: test.video,
                    tracks: Vec::new(),
                    show_cursor: true,
                };
                Running::Recording(Box::new(Recorder::start(&test.display, &settings)?))
            }
        })
    }
}

fn capture_options(test: &RecordTest) -> CaptureOptions {
    CaptureOptions {
        min_update_interval: test.display.min_update_interval(test.video.fps),
        show_cursor: true,
        held_frames: 1,
    }
}

pub enum Running {
    Nothing,
    Capture(CaptureSession),
    Recording(Box<Recorder>),
}

impl Running {
    pub fn stop(self) -> Result<()> {
        match self {
            Self::Nothing => {}
            Self::Capture(session) => drop(session),
            Self::Recording(recorder) => {
                recorder.stop()?;
            }
        }
        Ok(())
    }
}

/// Measures how much a GPU-bound load slows down while each of `workloads` runs.
/// They take turns, so background activity affects all of them alike.
pub fn run(test: &RecordTest, workloads: &[Workload]) -> Result<()> {
    let mut load = load::spawn(test.display_index)?;
    let mut losses = vec![Vec::new(); workloads.len()];
    let mut idle = read_phase(&mut load)?;
    for _ in 0..ROUNDS {
        for (workload, losses) in workloads.iter().zip(&mut losses) {
            let running = workload.start(test)?;
            let busy = read_phase(&mut load)?;
            running.stop()?;
            let idle_after = read_phase(&mut load)?;
            let alone = f64::midpoint(idle, idle_after);
            losses.push((alone - busy) / alone * 100.0);
            idle = idle_after;
        }
    }
    let video = &test.video;
    println!(
        "{:?} {}x{} at {} FPS, load at {idle:.0} FPS",
        video.codec, video.width, video.height, video.fps
    );
    for (workload, losses) in workloads.iter().zip(&mut losses) {
        let loss = median(losses);
        let (best, worst) = (losses[0], losses[ROUNDS - 1]);
        println!("  {workload:?}: loss {loss:.1}% (rounds {best:.1} to {worst:.1})");
    }
    Ok(())
}

fn read_phase(load: &mut Helper) -> Result<f64> {
    for _ in 0..SETTLING_READINGS {
        load.read_line()?;
    }
    let mut readings = (0..READINGS)
        .map(|_| load.read_line()?.parse().context("the test load stopped"))
        .collect::<Result<Vec<f64>>>()?;
    Ok(median(&mut readings))
}

fn median(values: &mut [f64]) -> f64 {
    values.sort_by(f64::total_cmp);
    let middle = values.len() / 2;
    if values.len().is_multiple_of(2) {
        f64::midpoint(values[middle - 1], values[middle])
    } else {
        values[middle]
    }
}

#[cfg(test)]
mod tests {
    use super::median;

    #[test]
    fn finds_the_middle_value() {
        assert_eq!(median(&mut [9.0, 1.0, 5.0]), 5.0);
        assert_eq!(median(&mut [4.0, 1.0, 2.0, 100.0]), 3.0);
    }
}
