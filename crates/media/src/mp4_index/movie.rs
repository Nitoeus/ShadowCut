use std::io::Result;

use super::boxes::{Fields, child, children, version_and_flags, write_box};
use super::invalid;
use super::track_table::TrackTable;

/// Creates the final index from the description of the tracks at the start of
/// the file and from the samples that followed.
pub fn build(initial: &[u8], tables: &[TrackTable]) -> Result<Vec<u8>> {
    let movie_rate = Clock::of_media(child(initial, b"mvhd")?)?.rate;
    let mut tracks = Vec::new();
    for part in children(initial) {
        let (kind, body) = part?;
        if &kind == b"trak" {
            tracks.push(Track::new(body, movie_rate, tables)?);
        }
    }
    let length = tracks.iter().map(|track| track.end).max().unwrap_or(0);

    let mut out = Vec::new();
    let mut tracks = tracks.iter();
    let mut result = Ok(());
    write_box(&mut out, b"moov", |out| {
        result = rewrite(initial, out, |kind, body, out| {
            match kind {
                b"mvhd" => write_box(out, kind, |out| {
                    out.extend(Clock::set_length(body, MEDIA_LENGTH, length));
                }),
                b"trak" => tracks
                    .next()
                    .expect("the tracks were listed above")
                    .write(body, out)?,
                // Would announce fragments, which the final file does not have.
                b"mvex" => {}
                _ => return Ok(false),
            }
            Ok(true)
        });
    });
    result.map(|()| out)
}

/// A track with its times in ticks of the whole movie.
struct Track<'a> {
    table: Option<&'a TrackTable>,
    start: u64,
    end: u64,
}

impl<'a> Track<'a> {
    fn new(body: &[u8], movie_rate: u32, tables: &'a [TrackTable]) -> Result<Self> {
        let id = Clock::track_id(child(body, b"tkhd")?)?;
        let rate = Clock::of_media(child(child(body, b"mdia")?, b"mdhd")?)?.rate;
        let table = tables.iter().find(|table| table.id == id);
        let to_movie = |ticks: u64| ticks * u64::from(movie_rate) / u64::from(rate);
        let (start, end) = table.map_or((0, 0), |table| {
            (
                to_movie(table.start),
                to_movie(table.start + table.length()),
            )
        });
        Ok(Self { table, start, end })
    }

    fn write(&self, body: &[u8], out: &mut Vec<u8>) -> Result<()> {
        let mut result = Ok(());
        write_box(out, b"trak", |out| {
            result = rewrite(body, out, |kind, body, out| {
                match kind {
                    b"tkhd" => {
                        write_box(out, kind, |out| {
                            out.extend(Clock::set_length(body, TRACK_LENGTH, self.end));
                        });
                        self.write_delay(out);
                    }
                    b"edts" => {}
                    b"mdia" | b"minf" | b"stbl" => self.write_media(kind, body, out)?,
                    _ => return Ok(false),
                }
                Ok(true)
            });
        });
        result
    }

    /// Follows the way down to the list of samples.
    fn write_media(&self, kind: &[u8; 4], body: &[u8], out: &mut Vec<u8>) -> Result<()> {
        let mut result = Ok(());
        write_box(out, kind, |out| {
            result = rewrite(body, out, |inner, body, out| {
                match inner {
                    b"mdhd" => write_box(out, inner, |out| {
                        let length = self.table.map_or(0, TrackTable::length);
                        out.extend(Clock::set_length(body, MEDIA_LENGTH, length));
                    }),
                    b"minf" | b"stbl" => self.write_media(inner, body, out)?,
                    // These lists are empty and follow below.
                    b"stts" | b"stss" | b"stsc" | b"stsz" | b"stco" | b"co64" => {}
                    _ => return Ok(false),
                }
                Ok(true)
            });
            if kind == b"stbl" {
                match self.table {
                    Some(table) => table.write(out),
                    None => TrackTable::new(0, 0).write(out),
                }
            }
        });
        result
    }

    /// Tells players to wait before a track that starts late.
    fn write_delay(&self, out: &mut Vec<u8>) {
        const NOTHING: u32 = u32::MAX;
        const NORMAL_SPEED: u32 = 1 << 16;
        if self.start == 0 {
            return;
        }
        let edits = [(self.start, NOTHING), (self.end - self.start, 0)];
        write_box(out, b"edts", |out| {
            write_box(out, b"elst", |out| {
                out.extend(0u32.to_be_bytes());
                out.extend((edits.len() as u32).to_be_bytes());
                for (length, media_time) in edits {
                    for value in [clamp(length), media_time, NORMAL_SPEED] {
                        out.extend(value.to_be_bytes());
                    }
                }
            });
        });
    }
}

/// Copies all boxes, except those that `change` handled by itself.
fn rewrite(
    body: &[u8],
    out: &mut Vec<u8>,
    mut change: impl FnMut(&[u8; 4], &[u8], &mut Vec<u8>) -> Result<bool>,
) -> Result<()> {
    for part in children(body) {
        let (kind, body) = part?;
        if !change(&kind, body, out)? {
            write_box(out, &kind, |out| out.extend(body));
        }
    }
    Ok(())
}

/// Where the length is in the headers of movie and media: after the version,
/// two dates and the rate.
const MEDIA_LENGTH: [usize; 2] = [16, 24];
/// The same for tracks, which have a number and an empty field instead.
const TRACK_LENGTH: [usize; 2] = [20, 28];

/// The fields about time in the headers of the movie, tracks and media.
struct Clock {
    /// Ticks per second.
    rate: u32,
}

impl Clock {
    fn of_media(body: &[u8]) -> Result<Self> {
        match Self::after_dates(body)? {
            0 => Err(invalid("a track has no clock")),
            rate => Ok(Self { rate }),
        }
    }

    fn track_id(body: &[u8]) -> Result<u32> {
        Self::after_dates(body)
    }

    fn after_dates(body: &[u8]) -> Result<u32> {
        let mut fields = Fields(body);
        let (version, _) = version_and_flags(fields.u32()?);
        fields.versioned(version)?;
        fields.versioned(version)?;
        fields.u32()
    }

    /// Returns a copy of a header with another length. `positions` tells where
    /// the length is in version 0 and 1.
    fn set_length(body: &[u8], positions: [usize; 2], length: u64) -> Vec<u8> {
        let mut copy = body.to_vec();
        let is_large = body.first().is_some_and(|version| *version > 0);
        let position = positions[usize::from(is_large)];
        if is_large && let Some(field) = copy.get_mut(position..position + 8) {
            field.copy_from_slice(&length.to_be_bytes());
        } else if let Some(field) = copy.get_mut(position..position + 4) {
            field.copy_from_slice(&clamp(length).to_be_bytes());
        }
        copy
    }
}

/// Only recordings of more than a day reach this limit, and still play.
fn clamp(length: u64) -> u32 {
    u32::try_from(length).unwrap_or(u32::MAX)
}
