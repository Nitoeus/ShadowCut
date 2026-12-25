use std::io::Result;

use super::boxes::{Fields, child, children, version_and_flags};
use super::invalid;
use super::track_table::{Sample, TrackTable};

/// Marks a picture that needs earlier ones.
const DEPENDS_ON_OTHERS: u32 = 0x1_0000;

/// What a fragment says once for all of its samples.
#[derive(Default)]
struct Defaults {
    track: u32,
    /// Offsets of samples count from here.
    base: u64,
    duration: u32,
    size: u32,
    flags: u32,
}

/// Adds the samples of a fragment, which starts at `position` in the file.
pub fn read(body: &[u8], position: u64, tracks: &mut Vec<TrackTable>) -> Result<()> {
    for part in children(body) {
        let (kind, body) = part?;
        if &kind == b"traf" {
            read_track(body, position, tracks)?;
        }
    }
    Ok(())
}

fn read_track(body: &[u8], position: u64, tracks: &mut Vec<TrackTable>) -> Result<()> {
    let defaults = read_defaults(child(body, b"tfhd")?, position)?;
    let mut time = read_time(child(body, b"tfdt")?)?;
    let index = match tracks.iter().position(|table| table.id == defaults.track) {
        Some(index) => index,
        None => {
            tracks.push(TrackTable::new(defaults.track, time));
            tracks.len() - 1
        }
    };
    for part in children(body) {
        let (kind, body) = part?;
        if &kind == b"trun" {
            time = read_run(body, &defaults, time, &mut tracks[index])?;
        }
    }
    Ok(())
}

fn read_defaults(body: &[u8], position: u64) -> Result<Defaults> {
    let mut fields = Fields(body);
    let (_, present) = version_and_flags(fields.u32()?);
    let mut defaults = Defaults {
        track: fields.u32()?,
        base: position,
        ..Defaults::default()
    };
    if present & 0x01 != 0 {
        defaults.base = fields.u64()?;
    }
    if present & 0x02 != 0 {
        // Every track here has a single description.
        fields.u32()?;
    }
    for (flag, value) in [
        (0x08, &mut defaults.duration),
        (0x10, &mut defaults.size),
        (0x20, &mut defaults.flags),
    ] {
        if present & flag != 0 {
            *value = fields.u32()?;
        }
    }
    Ok(defaults)
}

fn read_time(body: &[u8]) -> Result<u64> {
    let mut fields = Fields(body);
    let (version, _) = version_and_flags(fields.u32()?);
    fields.versioned(version)
}

/// Reads samples that lie next to each other. Returns the time after the last.
fn read_run(
    body: &[u8],
    defaults: &Defaults,
    mut time: u64,
    table: &mut TrackTable,
) -> Result<u64> {
    let mut fields = Fields(body);
    let (_, present) = version_and_flags(fields.u32()?);
    let has = |flag: u32| present & flag != 0;
    let count = fields.u32()?;
    if !has(0x001) {
        return Err(invalid("a fragment does not say where its samples are"));
    }
    let offset = u64::from(fields.u32()?);
    let mut first_flags = has(0x004).then(|| fields.u32()).transpose()?;

    table.start_chunk(defaults.base + offset);
    for _ in 0..count {
        let mut field = |flag, default| if has(flag) { fields.u32() } else { Ok(default) };
        let duration = field(0x100, defaults.duration)?;
        let size = field(0x200, defaults.size)?;
        let flags = field(0x400, defaults.flags)?;
        if field(0x800, 0)? != 0 {
            // Only encoders that reorder pictures need this. Ours must not.
            return Err(invalid("reordered pictures are not supported"));
        }
        let flags = first_flags.take().unwrap_or(flags);
        table.push(Sample {
            time,
            duration,
            size,
            is_keyframe: flags & DEPENDS_ON_OTHERS == 0,
        });
        time += u64::from(duration);
    }
    Ok(time)
}
