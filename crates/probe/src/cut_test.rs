use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{Context, Result, bail};
use shadowcut_editor::{
    ClipEdit, Estimator, ExportOptions, Footage, Item, Limits, Quality, RateControl, SoundLayout,
    Span, VideoCodec, export,
};

/// Cuts a clip the way the editor does and reports how long that takes.
///
/// `kept` lists the parts of the new clip in seconds, such as `4-6.25,0.5-2`.
/// Each change of a sound is `<number>:mute`, `<number>:<volume>`,
/// `<number>:<seconds to cut>`, `<number>:move<seconds>` or
/// `<number>:fade<seconds>`, and `zoom:<seconds>` shows the middle of the
/// picture twice as large. Changes count the seconds of the first clip.
pub fn run(
    source: &Path,
    target: &Path,
    kept: &str,
    options: &str,
    sounds: &[String],
) -> Result<()> {
    // Several files, with a line between them, are joined first.
    let paths = source.to_string_lossy();
    let paths: Vec<_> = paths.split('|').map(PathBuf::from).collect();
    let footage = Footage::read(&paths)?;
    let info = footage.info();
    println!(
        "{:.3} s, {}x{}, sounds: {:?}",
        info.length as f64 / 1e6,
        info.size.0,
        info.size.1,
        info.sounds
    );
    let mut edit = footage.unchanged();
    for change in sounds {
        change_sound(&mut edit, change)?;
    }
    keep(&mut edit, kept)?;
    let options = ExportOptions {
        sounds: if options.contains("separate") {
            SoundLayout::Separate
        } else {
            SoundLayout::Mixed
        },
        mixed_name: "All sounds".to_owned(),
        only_copy: options.contains("copy"),
        largest: options
            .split_once("-fit")
            .map(|(_, megabytes)| Ok::<_, anyhow::Error>(megabytes.parse::<u64>()? * 1_000_000))
            .transpose()?,
        limits: Limits {
            height: options.contains("720p").then_some(720),
            fps: options.contains("30fps").then_some(30),
        },
        quality: quality(options)?,
        sound_bitrate: ExportOptions::SOUND_BITRATE,
    };
    let estimate = Estimator::read(&footage)?.estimate(&edit, &options)?;
    println!(
        "Expected {:.1} MB, {:?}",
        estimate.bytes as f64 / 1e6,
        estimate.video
    );
    let start = Instant::now();
    export(&footage, &edit, &options, target, |_| true)?;
    println!("Finished in {:.2} s", start.elapsed().as_secs_f64());
    println!(
        "Written {:.1} MB",
        std::fs::metadata(target)?.len() as f64 / 1e6
    );
    Ok(())
}

/// Reads options such as `mixed-hevc-6mbps-cbr`.
fn quality(options: &str) -> Result<Quality> {
    let mut quality = Quality::default();
    for option in options.split('-') {
        match option {
            "h264" => quality.codec = Some(VideoCodec::H264),
            "hevc" => quality.codec = Some(VideoCodec::Hevc),
            "cbr" => quality.rate = RateControl::Constant,
            _ => {
                if let Some(mbps) = option.strip_suffix("mbps") {
                    quality.bitrate = Some(mbps.parse::<u64>()? * 1_000_000);
                }
            }
        }
    }
    Ok(quality)
}

/// Builds the clip from copies, in any order, and removes what was there.
fn keep(edit: &mut ClipEdit, kept: &str) -> Result<()> {
    let mut parts = Vec::new();
    for part in kept.split(',') {
        let mut only = edit.clone();
        only.keep_between(span(part)?);
        parts.push(only.copy(&all(&only)));
    }
    let original = all(edit);
    for part in parts {
        let (index, end) = (edit.pictures().len(), edit.content_end());
        edit.insert(&part, index, end, true);
    }
    edit.delete(&original, true);
    Ok(())
}

fn all(edit: &ClipEdit) -> Vec<Item> {
    edit.items().into_iter().map(|(item, _)| item).collect()
}

/// The pieces of one sound.
fn pieces_of(edit: &ClipEdit, sound: usize) -> Vec<Item> {
    let mut items = all(edit);
    items.retain(|item| matches!(item, Item::Sound(track, _) if *track == sound));
    items
}

fn change_sound(edit: &mut ClipEdit, change: &str) -> Result<()> {
    let (number, change) = change.split_once(':').context("name the sound first")?;
    if number == "zoom" {
        let picture = edit.pictures()[0].id;
        let zooms = edit.zooms_mut(picture).context("there is no picture")?;
        zooms.insert(span(change)?).context("too short")?;
        return Ok(());
    }
    let sound = number.parse::<usize>()?;
    let pieces = pieces_of(edit, sound);
    let Some(track) = edit.tracks.get_mut(sound) else {
        bail!("there is no sound {number}");
    };
    if change == "mute" {
        track.muted = true;
    } else if let Some(seconds) = change.strip_prefix("move") {
        edit.move_sounds(&pieces, micros(seconds)?);
    } else if let Some(seconds) = change.strip_prefix("fade") {
        let fade = micros(seconds)?;
        edit.for_sounds(&pieces, |piece| {
            (piece.fade_in, piece.fade_out) = (fade, fade)
        });
    } else if change.contains('-') {
        let cut = span(change)?;
        edit.split(&pieces, cut.start);
        edit.split(&pieces_of(edit, sound), cut.end);
        let inside: Vec<_> = pieces_of(edit, sound)
            .into_iter()
            .filter(|&item| {
                edit.span_of(item)
                    .is_some_and(|span| span.start == cut.start)
            })
            .collect();
        edit.delete(&inside, false);
    } else {
        track.volume = change.parse()?;
    }
    Ok(())
}

fn micros(text: &str) -> Result<i64> {
    Ok((text.parse::<f64>()? * 1e6).round() as i64)
}
fn span(text: &str) -> Result<Span> {
    let (start, end) = text.split_once('-').context("write seconds as 1.5-3")?;
    Ok(Span {
        start: micros(start)?,
        end: micros(end)?,
    })
}
