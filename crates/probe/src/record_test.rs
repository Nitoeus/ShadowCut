use std::path::PathBuf;
use std::time::Duration;

use anyhow::Result;
use shadowcut_capture::Display;
use shadowcut_engine::{AudioTrack, TrackSource};
use shadowcut_media::{VideoCodec, VideoSettings};

use crate::pattern;
use crate::recorder::{Recorder, RecordingSettings};
use crate::tone;
use crate::usage::UsageMeter;

/// Stand-ins for a game and a chat app, so real conversations are not recorded.
const TEST_SOUNDS: [(&str, u32); 2] = [("Game", 440), ("Chat", 1000)];
const WARM_UP: Duration = Duration::from_secs(1);

pub struct RecordTest {
    pub display_index: u32,
    pub display: Display,
    pub video: VideoSettings,
    pub duration: Duration,
    pub output: PathBuf,
}

/// Records an animated window and two test sounds, and reports the cost.
pub fn run(test: &RecordTest) -> Result<()> {
    let _pattern = pattern::spawn(test.display_index)?;
    let players = TEST_SOUNDS
        .iter()
        .map(|&(_, frequency)| tone::spawn(frequency, test.duration + WARM_UP * 5))
        .collect::<Result<Vec<_>>>()?;
    std::thread::sleep(WARM_UP);

    let tracks = TEST_SOUNDS
        .iter()
        .zip(&players)
        .map(|(&(name, _), player)| AudioTrack {
            name: name.to_owned(),
            source: TrackSource::Processes(vec![player.process_id()]),
        })
        .collect();
    let settings = RecordingSettings {
        output: test.output.clone(),
        video: test.video,
        tracks,
        show_cursor: true,
    };
    let recorder = Recorder::start(&test.display, &settings)?;
    // Opening the encoder is a one-time cost, so it is not counted.
    std::thread::sleep(WARM_UP);
    let at_start = recorder.frames();
    let meter = UsageMeter::start()?;
    std::thread::sleep(test.duration);
    let usage = meter.read()?;
    let frames = recorder.frames().since(&at_start);
    recorder.stop()?;

    println!(
        "{:?} {}x{} at {} FPS: recorded {}, encoder dropped {}, skipped {} of {} ({:.2}%)",
        test.video.codec,
        test.video.width,
        test.video.height,
        test.video.fps,
        frames.recorded,
        frames.dropped,
        frames.skipped(),
        frames.slots(),
        frames.skipped() as f64 / frames.slots().max(1) as f64 * 100.0
    );
    println!(
        "CPU {:.2}%, RAM {:.1} MB working set, {:.1} MB private",
        usage.cpu_percent, usage.working_set_mb, usage.private_mb
    );
    println!(
        "Start-up: skipped {} of {}",
        at_start.skipped(),
        at_start.slots()
    );
    Ok(())
}

pub fn parse_codec(name: &str) -> Option<VideoCodec> {
    match name {
        "h264" => Some(VideoCodec::H264),
        "hevc" => Some(VideoCodec::Hevc),
        _ => None,
    }
}
