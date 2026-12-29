//! Command-line harness that measures the recording pipeline.

mod audio_test;
mod capture_test;
mod cut_test;
mod helper;
mod impact_test;
mod load;
mod long_file_test;
mod pattern;
mod play_test;
mod record_test;
mod recorder;
mod repeat_test;
mod replay_test;
mod sync_test;
mod tone;
mod usage;
mod window;

use std::time::Duration;

use anyhow::{Context, Result, bail};
use shadowcut_capture::Display;
use shadowcut_engine::ReplayStorage;
use shadowcut_media::VideoSettings;

use crate::impact_test::Workload;
use crate::record_test::RecordTest;

const HELP: &str = "\
Usage:
  shadowcut-probe displays
  shadowcut-probe capture [display] [fps] [seconds]
  shadowcut-probe apps
  shadowcut-probe audio
  shadowcut-probe tone [hertz] [seconds]
  shadowcut-probe record <file> [display] [fps] [seconds] [h264|hevc] [height] [mbps]
  shadowcut-probe impact <file> [same options as record] [nothing,capture,conversion,recording]
  shadowcut-probe sync <file> [same options as record]
  shadowcut-probe replay <file> [same options as record] [disk|memory]
  shadowcut-probe long <file> [minutes]
  shadowcut-probe repeat <file> [same options as impact]
  shadowcut-probe play <clip> [seconds]
  shadowcut-probe cut <clip> <file> <kept seconds> [mixed|separate][-copy][-720p][-30fps][-h264|-hevc][-<n>mbps][-cbr][-fit<megabytes>] [sound:change]...";

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("displays") => list_displays(),
        Some("capture") => {
            let index = number(&args, 1, 0)?;
            let fps = number(&args, 2, 120)?;
            capture_test::run(index, &pick_display(index)?, fps, seconds(&args, 3, 5)?)
        }
        Some("pattern") => pattern::show(&pick_display(number(&args, 1, 0)?)?),
        Some("apps") => audio_test::list_apps(),
        Some("audio") => audio_test::check_separation(),
        Some("tone") => tone::play(number(&args, 1, 440)?, seconds(&args, 2, 1)?),
        Some("flash") => sync_test::flash(&pick_display(number(&args, 1, 0)?)?),
        Some("replay") => {
            let storage = match args.get(8).map(String::as_str) {
                Some("memory") => ReplayStorage::Memory,
                _ => ReplayStorage::Disk(std::env::temp_dir()),
            };
            replay_test::run(&record_options(&args)?, storage)
        }
        Some("sync") => sync_test::run(&record_options(&args)?),
        Some("load") => load::run(&pick_display(number(&args, 1, 0)?)?),
        Some("impact") => impact_test::run(&record_options(&args)?, &workloads(&args)?),
        Some("repeat") => repeat_test::run(&record_options(&args)?, workloads(&args)?[0]),
        Some("long") => {
            let path = args.get(1).context("name the output file")?;
            let length = Duration::from_secs(u64::from(number(&args, 2, 60)?) * 60);
            long_file_test::run(&pick_display(0)?, path.as_ref(), length)
        }
        Some("play") => {
            let clip = args.get(1).context("name the clip")?;
            play_test::run(clip.as_ref(), seconds(&args, 2, 5)?)
        }
        Some("cut") => {
            let [source, target, kept] = [1, 2, 3].map(|position| args.get(position));
            let options = args.get(4).map_or("mixed", String::as_str);
            cut_test::run(
                source.context("name the clip")?.as_ref(),
                target.context("name the output file")?.as_ref(),
                kept.context("say what to keep, such as 1-3,5-7.5")?,
                options,
                args.get(5..).unwrap_or_default(),
            )
        }
        Some("record") => record_test::run(&record_options(&args)?),
        _ => {
            println!("{HELP}");
            Ok(())
        }
    }
}

fn workloads(args: &[String]) -> Result<Vec<Workload>> {
    let names = args.get(8).map_or("recording", String::as_str);
    names.split(',').map(Workload::parse).collect()
}

fn record_options(args: &[String]) -> Result<RecordTest> {
    let output = args.get(1).context("name the output file")?.into();
    let display_index = number(args, 2, 0)?;
    let display = pick_display(display_index)?;
    let codec = args.get(5).map_or("h264", String::as_str);
    let height = number(args, 6, display.height)?;
    // Encoders need even dimensions.
    let width = display.width * height / display.height / 2 * 2;
    let video = VideoSettings {
        codec: record_test::parse_codec(codec)
            .with_context(|| format!("'{codec}' is not a supported codec"))?,
        width,
        height,
        fps: number(args, 3, 120)?,
        bitrate: u64::from(number(args, 7, 40)?) * 1_000_000,
    };
    Ok(RecordTest {
        display_index,
        display,
        video,
        duration: seconds(args, 4, 5)?,
        output,
    })
}

fn list_displays() -> Result<()> {
    for (index, display) in Display::all()?.iter().enumerate() {
        println!(
            "{index}: {} {}x{} @ {} Hz{}",
            display.name,
            display.width,
            display.height,
            display.refresh_hz,
            if display.is_primary() {
                " (primary)"
            } else {
                ""
            }
        );
    }
    Ok(())
}

fn pick_display(index: u32) -> Result<Display> {
    Display::all()?
        .into_iter()
        .nth(index as usize)
        .with_context(|| format!("display {index} is not connected"))
}

fn seconds(args: &[String], position: usize, default: u32) -> Result<Duration> {
    Ok(Duration::from_secs(number(args, position, default)?.into()))
}

fn number(args: &[String], position: usize, default: u32) -> Result<u32> {
    let Some(text) = args.get(position) else {
        return Ok(default);
    };
    match text.parse() {
        Ok(value) => Ok(value),
        Err(_) => bail!("'{text}' is not a whole number"),
    }
}
