use std::time::{Duration, Instant};

use anyhow::Result;
use shadowcut_engine::{
    AppFilter, AudioTrack, ReplaySettings, ReplayStorage, Session, SessionSettings, TrackSource,
};

use crate::pattern;
use crate::record_test::RecordTest;
use crate::tone;
use crate::usage::UsageMeter;

const REPLAY_LENGTH: Duration = Duration::from_secs(4);
const RUNNING_TIME: Duration = Duration::from_secs(7);
/// Starts late, so the test also covers apps that join a running session.
const TONE: u32 = 440;

/// Saves a replay while a recording runs, both from one session.
pub fn run(test: &RecordTest, storage: ReplayStorage) -> Result<()> {
    let _pattern = pattern::spawn(test.display_index)?;
    let settings = SessionSettings {
        video: test.video,
        tracks: vec![AudioTrack {
            name: "Tone".to_owned(),
            source: TrackSource::Apps(AppFilter::Named(vec!["shadowcut-probe".to_owned()])),
        }],
        left_out: Vec::new(),
        mix_name: "All sounds".to_owned(),
        show_cursor: true,
        replay: Some(ReplaySettings {
            length: REPLAY_LENGTH,
            storage,
        }),
    };
    let session = Session::start(&test.display, &settings)?;
    std::thread::sleep(Duration::from_secs(1));
    let _player = tone::spawn(TONE, RUNNING_TIME * 3)?;
    let meter = UsageMeter::start()?;
    std::thread::sleep(RUNNING_TIME);
    let usage = meter.read()?;

    let recording = test.output.with_extension("recording.mp4");
    session.start_recording(&recording)?;
    let started = Instant::now();
    std::thread::sleep(Duration::from_secs(1));
    let asked = Instant::now();
    let length = session.save_replay(&test.output, REPLAY_LENGTH)?;
    println!(
        "Replay of {:.2} s saved in {} ms",
        length.as_secs_f64(),
        asked.elapsed().as_millis()
    );
    let recorded = started.elapsed();
    session.stop_recording()?;
    println!("Recorded {:.2} s beside it", recorded.as_secs_f64());
    println!(
        "CPU {:.2}%, RAM {:.1} MB working set, {:.1} MB private",
        usage.cpu_percent, usage.working_set_mb, usage.private_mb
    );
    for problem in session.take_problems() {
        println!("Problem: {problem}");
    }
    let frames = session.stop()?;
    println!("Skipped {} of {} frames", frames.skipped(), frames.slots());
    Ok(())
}
