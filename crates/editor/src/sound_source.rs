use std::path::Path;

use shadowcut_audio::{CHANNELS, SAMPLE_RATE};
use shadowcut_media::{AudioDecoder, MediaReader, TrackFormat};

use crate::error::Result;
use crate::footage::{Footage, Kind};

const STEREO: usize = CHANNELS as usize;
const RATE: i64 = SAMPLE_RATE as i64;
/// Decoding needs some packets before the first useful sample. MP3 and WMA need
/// the most.
const RUN_UP: i64 = 8 * 1024;
/// How far to look for a track that has nothing to say for a while.
const LONGEST_SEARCH: i64 = RATE;

/// Converts microseconds to the number of a sample frame.
pub(crate) fn frame_at(micros: i64) -> i64 {
    (micros * RATE + 500_000).div_euclid(1_000_000)
}

/// Decodes all sounds of the footage side by side.
pub(crate) struct SoundSource {
    footage: Footage,
    /// The number of the clip that is open.
    open: usize,
    clip: ClipSounds,
    /// What was read of each sound of the open clip.
    samples: Vec<Vec<f32>>,
}

impl SoundSource {
    /// Samples per frame.
    pub const CHANNELS: usize = STEREO;

    pub fn open(footage: &Footage) -> Result<Self> {
        Ok(Self {
            clip: ClipSounds::open(&footage.clips()[0].path)?,
            footage: footage.clone(),
            open: 0,
            samples: Vec::new(),
        })
    }

    pub fn track_count(&self) -> usize {
        self.footage.info().sounds.len()
    }

    /// Fills one list of interleaved samples per sound, with silence where a
    /// clip has none.
    pub fn read(&mut self, start: i64, frames: usize, out: &mut [Vec<f32>]) -> Result<()> {
        for out in out.iter_mut() {
            out.clear();
            out.resize(frames * STEREO, 0.0);
        }
        let end = start + frames as i64;
        let mut position = start;
        while position < end {
            let (index, first, last) = self.clip_at(position);
            let count = (last.min(end) - position) as usize;
            if self.footage.clips()[index].kind == Kind::MissingMusic {
                position += count as i64;
                continue;
            }
            self.open_clip(index)?;
            self.clip.read(position - first, count, &mut self.samples)?;
            let filled = (position - start) as usize * STEREO;
            for (samples, &sound) in self.samples.iter().zip(&self.footage.clips()[index].sounds) {
                out[sound][filled..][..samples.len()].copy_from_slice(samples);
            }
            position += count as i64;
        }
        Ok(())
    }

    /// The clip at a frame, with its own first frame and the one after its last.
    fn clip_at(&self, frame: i64) -> (usize, i64, i64) {
        let clips = self.footage.clips();
        let after = clips.partition_point(|clip| frame_at(clip.start) <= frame);
        let index = after.saturating_sub(1);
        let next = clips.get(index + 1);
        let last = next.map_or(i64::MAX, |next| frame_at(next.start));
        (index, frame_at(clips[index].start), last)
    }

    fn open_clip(&mut self, index: usize) -> Result<()> {
        if self.open != index {
            self.clip = ClipSounds::open(&self.footage.clips()[index].path)?;
            self.open = index;
        }
        self.samples.resize(self.clip.tracks.len(), Vec::new());
        Ok(())
    }
}

/// Decodes all sounds of one clip side by side.
struct ClipSounds {
    reader: MediaReader,
    tracks: Vec<Track>,
    /// Everything before this frame is forgotten.
    position: i64,
    /// Where the file was read to.
    read_until: i64,
    has_ended: bool,
}

impl ClipSounds {
    fn open(path: &Path) -> Result<Self> {
        let mut reader = MediaReader::open(path)?;
        let tracks = reader.separate_sounds();
        reader.select(&tracks);
        let tracks = tracks
            .into_iter()
            .map(|index| Track::new(index, reader.format(index)?))
            .collect::<Result<_>>()?;
        Ok(Self {
            reader,
            tracks,
            position: 0,
            read_until: 0,
            has_ended: false,
        })
    }

    /// Fills one list of interleaved samples per track, with silence where a
    /// track has none.
    fn read(&mut self, start: i64, frames: usize, out: &mut [Vec<f32>]) -> Result<()> {
        if start < self.position || start > self.read_until + RATE {
            self.seek(start)?;
        }
        self.position = start;
        for track in &mut self.tracks {
            track.forget_before(start);
        }
        let end = start + frames as i64;
        while !self.has_ended
            && self.read_until < end + LONGEST_SEARCH
            && self.tracks.iter().any(|track| track.end() < end)
        {
            self.read_packet()?;
        }
        for (track, out) in self.tracks.iter().zip(out) {
            track.copy(start, frames, out);
        }
        Ok(())
    }

    fn read_packet(&mut self) -> Result<()> {
        let Some(index) = self.reader.read()? else {
            self.has_ended = true;
            return Ok(());
        };
        let Some(track) = self.tracks.iter_mut().find(|track| track.index == index) else {
            return Ok(());
        };
        self.read_until = track.decode(&self.reader)?;
        Ok(())
    }

    fn seek(&mut self, start: i64) -> Result<()> {
        let Some(first) = self.tracks.first() else {
            return Ok(());
        };
        let from = (start - RUN_UP).max(0);
        self.reader.seek(first.index, first.to_ticks(from))?;
        self.read_until = from;
        self.has_ended = false;
        for track in &mut self.tracks {
            track.restart(start);
        }
        Ok(())
    }
}

struct Track {
    index: usize,
    format: TrackFormat,
    decoder: AudioDecoder,
    samples: Vec<f32>,
    /// The number of the first frame in `samples`.
    start: i64,
}

impl Track {
    fn new(index: usize, format: TrackFormat) -> Result<Self> {
        Ok(Self {
            index,
            decoder: AudioDecoder::new(&format)?,
            format,
            samples: Vec::new(),
            start: 0,
        })
    }

    fn end(&self) -> i64 {
        self.start + (self.samples.len() / STEREO) as i64
    }

    fn to_ticks(&self, frame: i64) -> i64 {
        frame * i64::from(self.format.ticks_per_second()) / RATE
    }

    fn restart(&mut self, start: i64) {
        self.decoder.reset();
        self.samples.clear();
        self.start = start;
    }

    /// Decodes the last packet and returns when it starts.
    fn decode(&mut self, reader: &MediaReader) -> Result<i64> {
        let (samples, start) = (&mut self.samples, self.start);
        self.decoder.decode(reader, |first, decoded| {
            append(samples, start, first, decoded);
        })?;
        let ticks_per_second = i64::from(self.format.ticks_per_second().max(1));
        let started = reader.packet_ticks();
        Ok(started.map_or(self.end(), |ticks| ticks * RATE / ticks_per_second))
    }

    fn forget_before(&mut self, frame: i64) {
        let available = (self.samples.len() / STEREO) as i64;
        let forgotten = (frame - self.start).clamp(0, available);
        self.samples.drain(..forgotten as usize * STEREO);
        self.start += forgotten;
    }

    fn copy(&self, start: i64, frames: usize, out: &mut Vec<f32>) {
        let length = frames * STEREO;
        let skipped = (start - self.start).max(0) as usize * STEREO;
        let available = self.samples.get(skipped..).unwrap_or_default();
        out.clear();
        out.extend_from_slice(&available[..length.min(available.len())]);
        out.resize(length, 0.0);
    }
}

/// Puts decoded samples where they belong: gaps become silent, and what is
/// already there, or was skipped on purpose, is left out.
fn append(samples: &mut Vec<f32>, start: i64, at: i64, decoded: &[f32]) {
    let end = start + (samples.len() / STEREO) as i64;
    if at > end {
        samples.resize((at - start) as usize * STEREO, 0.0);
    }
    let known = (end - at).max(0) as usize * STEREO;
    samples.extend_from_slice(decoded.get(known..).unwrap_or_default());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_frames_exactly() {
        assert_eq!(frame_at(1_000_000), 48_000);
        assert_eq!(frame_at(20_833), 1000);
        assert_eq!(frame_at(0), 0);
    }

    #[test]
    fn fills_gaps_with_silence() {
        let mut samples = vec![1.0, 1.0];
        append(&mut samples, 10, 13, &[2.0, 2.0]);
        assert_eq!(samples, [1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 2.0, 2.0]);
    }

    #[test]
    fn leaves_out_what_is_known() {
        let mut samples = vec![1.0, 1.0];
        append(&mut samples, 10, 10, &[5.0, 5.0, 2.0, 2.0]);
        assert_eq!(samples, [1.0, 1.0, 2.0, 2.0]);
        append(&mut samples, 10, 3, &[7.0, 7.0]);
        assert_eq!(samples.len(), 4);
    }
}
