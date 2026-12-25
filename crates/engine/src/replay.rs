use std::collections::VecDeque;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use shadowcut_media::{EncodedPacket, Mp4Writer, TrackFormat};

use crate::VIDEO_TRACK;
use crate::error::{EngineError, Result};
use crate::ring::{ReplayStorage, Ring};

/// A clip starts on a keyframe, so a little more than its length is kept.
const KEYFRAME_RESERVE: Duration = Duration::from_secs(2);
/// Keeps recording from catching up with a clip that is being saved.
const SAVING_RESERVE: Duration = Duration::from_secs(5);
/// Room for moments in which the encoder exceeds its limit.
const BITRATE_RESERVE: f64 = 1.1;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplaySettings {
    pub length: Duration,
    pub storage: ReplayStorage,
}

/// Always holds the newest part of the recording, already encoded.
pub(crate) struct ReplayBuffer {
    ring: Arc<Ring>,
    entries: VecDeque<Entry>,
    kept_micros: i64,
}

/// Where a packet is stored and how it is played.
#[derive(Clone, Copy, Debug)]
struct Entry {
    offset: u64,
    size: usize,
    track: usize,
    keyframe: bool,
    pts: i64,
    dts: i64,
    duration: i64,
    /// Time since the session started.
    micros: i64,
}

impl ReplayBuffer {
    /// `bitrate` is the highest total of all tracks, in bits per second.
    pub fn new(settings: &ReplaySettings, bitrate: u64) -> std::io::Result<Self> {
        let kept = settings.length + KEYFRAME_RESERVE;
        let seconds = (kept + SAVING_RESERVE).as_secs_f64();
        let capacity = (bitrate as f64 / 8.0 * seconds * BITRATE_RESERVE) as u64;
        Ok(Self {
            ring: Arc::new(Ring::new(&settings.storage, capacity)?),
            entries: VecDeque::new(),
            kept_micros: kept.as_micros() as i64,
        })
    }

    pub fn push(
        &mut self,
        track: usize,
        micros: i64,
        packet: &EncodedPacket<'_>,
    ) -> std::io::Result<()> {
        let offset = self.ring.append(packet.data)?;
        self.entries.push_back(Entry {
            offset,
            size: packet.data.len(),
            track,
            keyframe: packet.keyframe,
            pts: packet.pts,
            dts: packet.dts,
            duration: packet.duration,
            micros,
        });
        let oldest = self.ring.oldest();
        while self
            .entries
            .front()
            .is_some_and(|entry| entry.offset < oldest || entry.micros < micros - self.kept_micros)
        {
            self.entries.pop_front();
        }
        Ok(())
    }

    /// Selects the last `length` before `end`, or less if there is not that much.
    pub fn select(&self, end: Duration, length: Duration) -> Option<ReplayClip> {
        let end = end.as_micros() as i64;
        let wanted = end - length.as_micros() as i64;
        let keyframes = || {
            self.entries
                .iter()
                .filter(|entry| entry.track == VIDEO_TRACK && entry.keyframe && entry.micros < end)
                .map(|entry| entry.micros)
        };
        // The last keyframe before the wanted start, or else the first one.
        let start = keyframes()
            .take_while(|&micros| micros <= wanted)
            .last()
            .or_else(|| keyframes().next())?;
        let entries = self
            .entries
            .iter()
            .filter(|entry| (start..end).contains(&entry.micros))
            .copied()
            .collect();
        Some(ReplayClip {
            ring: Arc::clone(&self.ring),
            entries,
            start,
            end,
        })
    }
}

/// A part of the replay buffer that can be saved while recording goes on.
pub(crate) struct ReplayClip {
    ring: Arc<Ring>,
    entries: Vec<Entry>,
    start: i64,
    end: i64,
}

impl ReplayClip {
    /// Writes the clip to a file without encoding it again.
    pub fn save(&self, path: &Path, tracks: &[TrackFormat]) -> Result<Duration> {
        let mut writer = Mp4Writer::create(path, tracks)?;
        let mut data = Vec::new();
        for entry in &self.entries {
            data.resize(entry.size, 0);
            self.ring
                .read(entry.offset, &mut data)
                .map_err(EngineError::ReplayStorage)?;
            let packet = EncodedPacket {
                data: &data,
                pts: entry.pts,
                dts: entry.dts,
                duration: entry.duration,
                keyframe: entry.keyframe,
            };
            let shift = tracks[entry.track].ticks(self.start);
            writer.write(entry.track, &packet.earlier_by(shift))?;
        }
        writer.finish()?;
        Ok(Duration::from_micros((self.end - self.start) as u64))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: i64 = 100_000;

    /// Ten frames per second with a keyframe every second.
    fn buffer(length: u64, seconds: i64) -> ReplayBuffer {
        let settings = ReplaySettings {
            length: Duration::from_secs(length),
            storage: ReplayStorage::Memory,
        };
        let mut buffer = ReplayBuffer::new(&settings, 8_000).unwrap();
        for index in 0..seconds * 10 {
            let packet = EncodedPacket {
                data: &[index as u8; 10],
                pts: index,
                dts: index,
                duration: 1,
                keyframe: index % 10 == 0,
            };
            buffer.push(VIDEO_TRACK, index * FRAME, &packet).unwrap();
        }
        buffer
    }

    fn span(buffer: &ReplayBuffer, end: u64, length: u64) -> Option<(i64, usize)> {
        buffer
            .select(Duration::from_secs(end), Duration::from_secs(length))
            .map(|clip| (clip.start / FRAME, clip.entries.len()))
    }

    #[test]
    fn starts_on_the_keyframe_before_the_wanted_length() {
        let buffer = buffer(5, 20);
        assert_eq!(span(&buffer, 20, 5), Some((150, 50)));
        let clip = buffer.select(Duration::from_millis(19_500), Duration::from_secs(5));
        assert_eq!(clip.unwrap().start, 140 * FRAME);
    }

    #[test]
    fn saves_what_there_is_when_replay_just_started() {
        assert_eq!(span(&buffer(30, 3), 3, 30), Some((0, 30)));
        assert_eq!(span(&buffer(30, 0), 3, 30), None);
    }

    #[test]
    fn forgets_old_packets() {
        let buffer = buffer(5, 60);
        assert!(buffer.entries.len() <= 71);
        assert!(buffer.entries[0].offset >= buffer.ring.oldest());
    }

    #[test]
    fn stays_within_its_storage_when_the_bitrate_is_too_high() {
        let settings = ReplaySettings {
            length: Duration::from_secs(5),
            storage: ReplayStorage::Memory,
        };
        let mut buffer = ReplayBuffer::new(&settings, 80).unwrap();
        for index in 0..100 {
            let packet = EncodedPacket {
                data: &[0; 10],
                pts: index,
                dts: index,
                duration: 1,
                keyframe: true,
            };
            buffer.push(VIDEO_TRACK, index, &packet).unwrap();
        }
        assert!(buffer.entries.len() * 10 <= 132);
    }
}
