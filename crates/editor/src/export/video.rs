use shadowcut_media::{
    Area, EncodedPacket, GpuFramePool, Look, MediaReader, Mp4Writer, PictureScaler, RateControl,
    TrackFormat, VideoEncoder, VideoSettings,
};

use super::budget::Budget;
use super::video_index::VideoIndex;
use super::{ExportOptions, VIDEO_TRACK};
use crate::error::{EditorError, Result};
use crate::footage::{Footage, PlacedClip};
use crate::playlist::{Part, Playlist};
use crate::video_source::{VideoSource, graphics_card};

/// Writes the pictures that remain.
pub(super) enum VideoExport {
    Copy(VideoCopy),
    Encode(Box<VideoEncode>),
}

impl VideoExport {
    /// Encodes the pictures again only if there is no other way. `copied` is the
    /// clip whose pictures could stay as they are.
    pub fn open(
        footage: &Footage,
        index: &VideoIndex,
        playlist: &Playlist,
        copied: Option<usize>,
        (options, budget): (&ExportOptions, Option<Budget>),
    ) -> Result<Self> {
        let parts = playlist.joined();
        let fits = |clip: &usize| {
            index.can_be_copied(*clip, &parts)
                && budget.is_none_or(|budget| index.fits(playlist, budget))
        };
        if let Some(clip) = copied.filter(fits) {
            let copy = VideoCopy::open(&footage.clips()[clip], parts)?;
            return Ok(Self::Copy(copy));
        }
        let settings = index.settings_for(playlist, options, budget);
        let rate = options.quality().rate;
        let encode = VideoEncode::open(footage, &settings, rate, playlist)?;
        Ok(Self::Encode(Box::new(encode)))
    }

    pub fn format(&self) -> Result<TrackFormat> {
        match self {
            Self::Copy(copy) => Ok(copy.reader.format(copy.track)?),
            Self::Encode(encode) => Ok(encode.encoder.format()?),
        }
    }

    /// Writes all pictures before a time in the result.
    pub fn write_until(&mut self, time: i64, writer: &mut Mp4Writer) -> Result<()> {
        match self {
            Self::Copy(copy) => copy.write_until(time, writer),
            Self::Encode(encode) => encode.write_until(time, writer),
        }
    }

    pub fn finish(&mut self, writer: &mut Mp4Writer) -> Result<()> {
        match self {
            Self::Copy(_) => Ok(()),
            Self::Encode(encode) => encode.finish(writer),
        }
    }
}

/// Copies the encoded pictures as they are.
pub(super) struct VideoCopy {
    reader: MediaReader,
    track: usize,
    format: TrackFormat,
    /// Where the clip starts in the footage.
    clip_start: i64,
    parts: Vec<Part>,
    /// The number of the current part.
    current: usize,
    state: Position,
    last_ticks: Option<i64>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Position {
    /// The current part was not found in the file yet.
    BeforePart,
    /// The next picture must be read first.
    NeedsPicture,
    /// The next picture waits to be written.
    HasPicture,
}

impl VideoCopy {
    fn open(clip: &PlacedClip, parts: Vec<Part>) -> Result<Self> {
        let mut reader = MediaReader::open(&clip.path)?;
        let track = reader.video_track().ok_or(EditorError::NoVideo)?;
        reader.select(&[track]);
        Ok(Self {
            format: reader.format(track)?,
            reader,
            track,
            clip_start: clip.start,
            parts,
            current: 0,
            state: Position::BeforePart,
            last_ticks: None,
        })
    }

    fn write_until(&mut self, time: i64, writer: &mut Mp4Writer) -> Result<()> {
        while let Some(part) = self.parts.get(self.current) {
            let start = self.format.ticks(part.source.start - self.clip_start);
            let end = self.format.ticks(part.source.end - self.clip_start);
            let shown = self.format.ticks(part.start);
            match self.state {
                Position::BeforePart => {
                    self.reader.seek(self.track, start)?;
                    self.state = Position::NeedsPicture;
                    continue;
                }
                Position::NeedsPicture if self.reader.read()?.is_none() => {
                    self.next_part();
                    continue;
                }
                _ => self.state = Position::HasPicture,
            }
            let packet = self.reader.packet();
            if packet.pts >= end {
                self.next_part();
                continue;
            }
            let ticks = packet.pts - start + shown;
            if self.format.micros(ticks) >= time {
                return Ok(());
            }
            // Rounding must not put two pictures at the same time, or the first one
            // before the start.
            let ticks = ticks.max(self.last_ticks.map_or(0, |last| last + 1));
            writer.write(VIDEO_TRACK, &packet.earlier_by(packet.pts - ticks))?;
            self.last_ticks = Some(ticks);
            self.state = Position::NeedsPicture;
        }
        Ok(())
    }

    fn next_part(&mut self) {
        self.current += 1;
        self.state = Position::BeforePart;
    }
}

/// Decodes the pictures and encodes them again, all on the graphics card.
pub(super) struct VideoEncode {
    source: VideoSource,
    scaler: PictureScaler,
    pool: GpuFramePool,
    encoder: VideoEncoder,
    size: (u32, u32),
    fps: i64,
    parts: Vec<Part>,
    /// The number of the current part.
    current: usize,
    /// The time in the footage of the next picture, once the part was started.
    next: Option<i64>,
    last_slot: Option<i64>,
}

impl VideoEncode {
    fn open(
        footage: &Footage,
        settings: &VideoSettings,
        rate: RateControl,
        playlist: &Playlist,
    ) -> Result<Self> {
        let gpu = graphics_card()?;
        let size = (settings.width, settings.height);
        let pool = GpuFramePool::new(&gpu.device, size.0, size.1)?;
        Ok(Self {
            source: VideoSource::open(&gpu, footage)?,
            scaler: PictureScaler::new(&gpu.device, &gpu.context, size)?,
            encoder: VideoEncoder::for_file(settings, rate, &pool)?,
            pool,
            size,
            fps: i64::from(settings.fps),
            parts: playlist.parts().to_vec(),
            current: 0,
            next: None,
            last_slot: None,
        })
    }

    fn write_until(&mut self, time: i64, writer: &mut Mp4Writer) -> Result<()> {
        while let Some(part) = self.parts.get(self.current).cloned() {
            // The first picture may have appeared before the part starts.
            let next = self.next.unwrap_or(part.source.start);
            if next >= part.source.end {
                self.current += 1;
                self.next = None;
                continue;
            }
            let shown = part.on_timeline(next);
            if shown >= time {
                return Ok(());
            }
            self.source.show(next)?;
            let following = following(next, self.next_change(&part, next)?);
            let replaced = part.on_timeline(following.min(part.source.end));
            let is_last = self.current + 1 == self.parts.len() && following >= part.source.end;
            // Of several pictures for the same place, only the last one counts.
            if is_last || self.slot(replaced) > self.slot(shown) {
                self.encode(part.shown_at(next), shown, writer)?;
            }
            self.next = Some(following);
        }
        Ok(())
    }

    /// The number of the picture at a time in the result.
    fn slot(&self, shown: i64) -> i64 {
        (shown * self.fps + 500_000) / 1_000_000
    }

    /// When the part looks different again, in times of the footage.
    fn next_change(&mut self, part: &Part, time: i64) -> Result<Option<i64>> {
        let step = (1_000_000 / self.fps).max(1);
        let change = part.next_change(time, step);
        // While the picture moves, every new one also shows what is current.
        if part.is_changing(time) {
            return Ok(change);
        }
        Ok(self.source.next_change()?.into_iter().chain(change).min())
    }

    /// Encodes a part of the current picture for a time of the timeline.
    fn encode(
        &mut self,
        (area, look): (Area, Look),
        shown: i64,
        writer: &mut Mp4Writer,
    ) -> Result<()> {
        let slot = self.slot(shown);
        if self.last_slot.is_some_and(|last| slot <= last) {
            return Ok(());
        }
        let Some(frame) = self.source.current() else {
            return Ok(());
        };
        self.last_slot = Some(slot);
        let whole = look.fitting(frame.size(), self.size);
        let mut target = self.pool.acquire()?;
        let part = (whole.part(area), look);
        self.scaler.write(frame, part, &target)?;
        target.set_slot(slot as u64);
        writing(writer, |write| self.encoder.encode(&target, write))
    }

    fn finish(&mut self, writer: &mut Mp4Writer) -> Result<()> {
        writing(writer, |write| self.encoder.finish(write))
    }
}

/// Where to go on after what is shown at `time`. Always later, or a strange file
/// could hold up the export forever.
fn following(time: i64, change: Option<i64>) -> i64 {
    change.map_or(i64::MAX, |change| change.max(time + 1))
}

/// Writes what an encoder produces and reports the first problem.
fn writing(
    writer: &mut Mp4Writer,
    encode: impl FnOnce(&mut dyn FnMut(&EncodedPacket<'_>)) -> shadowcut_media::Result<()>,
) -> Result<()> {
    let mut written = Ok(());
    encode(&mut |packet| {
        if written.is_ok() {
            written = writer.write(VIDEO_TRACK, packet);
        }
    })?;
    Ok(written?)
}

#[cfg(test)]
mod tests {
    use shadowcut_media::TrackClock;

    use super::*;

    #[test]
    fn always_gets_to_the_next_picture() {
        assert_eq!(following(5, None), i64::MAX);
        assert_eq!(following(5, Some(9)), 9);
        for stuck in [4, 5] {
            assert_eq!(following(5, Some(stuck)), 6);
        }
        // Goes through a clip like the export does.
        for rate in [15_360, 720_000, 10_000_000] {
            let clock = TrackClock::new(rate);
            let pictures: Vec<_> = (0..600).map(|n| n * i64::from(rate) / 60 + n % 7).collect();
            let (mut time, mut steps) = (0, 0);
            while time < i64::MAX {
                let after = pictures.partition_point(|&picture| picture <= clock.ticks(time));
                let change = pictures.get(after).map(|&picture| clock.micros(picture));
                time = following(time, change);
                steps += 1;
            }
            assert_eq!(steps, pictures.len(), "at {rate}");
        }
    }
}
