use std::iter::once;
use std::ops::Range;

use shadowcut_media::{FrameInfo, MediaReader, TrackClock, VideoCodec, VideoSettings, frame_rate};

use super::ExportOptions;
use super::budget::{Budget, even};
use super::limits::Limits;
use super::quality::HEVC_SHARE;
use crate::clip::HIGHEST_FPS;
use crate::error::{EditorError, Result};
use crate::footage::{Footage, Kind};
use crate::playlist::{Part, Playlist};
use crate::spans::Span;

/// Encoding a second time needs a little more data for the same quality.
const QUALITY_RESERVE: f64 = 1.25;
const LOWEST_BITRATE: u64 = 4_000_000;
const HIGHEST_BITRATE: u64 = 200_000_000;
/// Fewer pictures per second would make a zoom jerky.
const SMOOTH_FPS: u32 = 30;

/// Where the pictures of the footage are and what they look like.
pub(super) struct VideoIndex {
    /// By the numbers of the footage. Music has no pictures.
    clips: Vec<Option<ClipIndex>>,
    /// Nothing if the picture has a codec that cannot be written.
    codec: Option<VideoCodec>,
    size: (u32, u32),
    fps: u32,
}

/// The pictures of one clip, one after another.
struct ClipIndex {
    /// Where the clip starts in the footage.
    start: i64,
    clock: TrackClock,
    frames: Vec<FrameInfo>,
    /// The bytes of all pictures before each one, and at the end those of all.
    bytes: Vec<u64>,
    /// See [`MediaReader::reorders_pictures`].
    is_reordered: bool,
}

impl VideoIndex {
    pub fn read(footage: &Footage) -> Result<Self> {
        let mut codec = None;
        let mut clips = Vec::new();
        for clip in footage.clips() {
            if clip.kind != Kind::Clip {
                clips.push(None);
                continue;
            }
            let reader = MediaReader::open(&clip.path)?;
            let track = reader.video_track().ok_or(EditorError::NoVideo)?;
            codec = codec.or(reader.video_codec(track));
            let (clock, frames) = (reader.format(track)?.clock(), reader.frames(track));
            clips.push(Some(ClipIndex {
                is_reordered: reader.reorders_pictures(track)?,
                ..ClipIndex::new(clip.start, clock, frames)
            }));
        }
        Ok(Self::new(clips, codec, footage.info().size))
    }

    fn new(clips: Vec<Option<ClipIndex>>, codec: Option<VideoCodec>, size: (u32, u32)) -> Self {
        let rates = clips
            .iter()
            .flatten()
            .map(|clip| frame_rate(&clip.frames, clip.clock.ticks_per_second(), HIGHEST_FPS));
        Self {
            fps: rates.max().unwrap_or(HIGHEST_FPS),
            clips,
            codec,
            size,
        }
    }

    pub fn codec(&self) -> Option<VideoCodec> {
        self.codec
    }

    /// Whether the pictures of a clip are stored in an order that cannot be
    /// copied.
    pub fn is_reordered(&self, clip: usize) -> bool {
        let clip = self.clips[clip].as_ref();
        clip.is_some_and(|clip| clip.is_reordered)
    }

    /// The last time up to `micros` where a clip can be continued, both in the
    /// footage.
    pub fn keyframe_before(&self, clip: usize, micros: i64) -> i64 {
        let Some(clip) = &self.clips[clip] else {
            return micros;
        };
        let ticks = clip.clock.ticks(micros - clip.start);
        clip.start
            + clip
                .frames
                .iter()
                .rfind(|frame| frame.is_keyframe && frame.ticks <= ticks)
                .map_or(0, |frame| clip.clock.micros(frame.ticks))
    }

    /// Whether every part can be played without the pictures before it.
    pub fn can_be_copied(&self, clip: usize, parts: &[Part]) -> bool {
        let Some(clip) = &self.clips[clip] else {
            return false;
        };
        parts.iter().all(|part| {
            let start = clip.clock.ticks(part.source.start - clip.start);
            clip.frames
                .binary_search_by_key(&start, |frame| frame.ticks)
                .is_ok_and(|index| clip.frames[index].is_keyframe)
        })
    }

    /// Whether the pictures are small enough as they are, and can be shared.
    pub fn fits(&self, playlist: &Playlist, budget: Budget) -> bool {
        let (bytes, _) = self.amount(playlist);
        let seconds = playlist.length().max(1) as f64 / 1e6;
        self.codec == Some(VideoCodec::H264) && bytes * 8.0 / seconds <= budget.video as f64
    }

    /// The bytes and the number of the pictures that remain. Quick even for long
    /// clips in many pieces, because the window asks after every change.
    pub fn amount(&self, playlist: &Playlist) -> (f64, f64) {
        let (mut bytes, mut count) = (0, 0);
        for clip in self.clips.iter().flatten() {
            for part in playlist.parts() {
                let Range { start, end } = clip.inside(part.source);
                bytes += clip.bytes[end] - clip.bytes[start];
                count += end - start;
            }
        }
        (bytes as f64, count as f64)
    }

    pub fn exceeds(&self, limits: Limits) -> bool {
        limits.change(self.size.1, self.fps)
    }

    /// Settings that follow the choices of the user.
    pub fn settings_for(
        &self,
        playlist: &Playlist,
        options: &ExportOptions,
        budget: Option<Budget>,
    ) -> VideoSettings {
        let limited = options.limits.apply(self.settings(playlist));
        match budget {
            Some(budget) => budget.limit(limited),
            None => options.quality().apply(limited),
        }
    }

    /// Settings that keep the quality of what remains.
    fn settings(&self, playlist: &Playlist) -> VideoSettings {
        let has_zoom = playlist.parts().iter().any(|part| !part.zooms.is_empty());
        let (bytes, count) = self.amount(playlist);
        let mut fps = self.fps;
        // The picture itself may hardly change, but coming closer must be smooth.
        while has_zoom && fps < SMOOTH_FPS {
            fps *= 2;
        }
        // Everything can play H.264. The other codecs in use, such as AV1, need as
        // little data as HEVC.
        let (codec, share) = match self.codec {
            Some(codec) => (codec, 1.0),
            None => (VideoCodec::H264, 1.0 / HEVC_SHARE),
        };
        // The encoder divides its bitrate evenly among all possible pictures.
        let bitrate = bytes / f64::max(count, 1.0) * 8.0 * f64::from(fps) * QUALITY_RESERVE * share;
        VideoSettings {
            codec,
            width: even(self.size.0),
            height: even(self.size.1),
            fps,
            bitrate: (bitrate as u64).clamp(LOWEST_BITRATE, HIGHEST_BITRATE),
        }
    }
}

impl ClipIndex {
    fn new(start: i64, clock: TrackClock, mut frames: Vec<FrameInfo>) -> Self {
        // Nearly every file lists them in order already.
        frames.sort_by_key(|frame| frame.ticks);
        let sums = frames.iter().scan(0, |sum, frame| {
            *sum += u64::from(frame.size);
            Some(*sum)
        });
        Self {
            start,
            clock,
            bytes: once(0).chain(sums).collect(),
            frames,
            is_reordered: false,
        }
    }

    /// The numbers of the pictures that start in a part of the footage.
    fn inside(&self, part: Span) -> Range<usize> {
        let before = |time: i64| {
            let ticks = self.clock.ticks(time - self.start);
            self.frames.partition_point(|frame| frame.ticks < ticks)
        };
        let start = before(part.start);
        start..before(part.end).max(start)
    }
}

#[cfg(test)]
pub(super) mod testing {
    use super::*;

    /// Knows a single clip with one picture at each of these ticks, of which
    /// every tenth is a keyframe.
    pub fn index(rate: u32, ticks: impl Iterator<Item = i64>, is_reordered: bool) -> VideoIndex {
        let frames = ticks.enumerate().map(|(number, ticks)| FrameInfo {
            ticks,
            is_keyframe: number % 10 == 0,
            size: 1000 + (number as u32 * 7919) % 5000,
        });
        let clip = ClipIndex {
            is_reordered,
            ..ClipIndex::new(0, TrackClock::new(rate), frames.collect())
        };
        VideoIndex::new(vec![Some(clip)], Some(VideoCodec::H264), (1920, 1080))
    }
}

#[cfg(test)]
mod tests {
    use super::testing::index;
    use super::*;
    use crate::footage::testing::footage;

    /// Goes through everything, which took too long for the window.
    fn amount_by_hand(index: &VideoIndex, playlist: &Playlist) -> (f64, f64) {
        let (mut bytes, mut count) = (0.0, 0.0);
        for clip in index.clips.iter().flatten() {
            for part in playlist.parts() {
                let start = clip.clock.ticks(part.source.start - clip.start);
                let end = clip.clock.ticks(part.source.end - clip.start);
                for frame in &clip.frames {
                    if (start..end).contains(&frame.ticks) {
                        bytes += f64::from(frame.size);
                        count += 1.0;
                    }
                }
            }
        }
        (bytes, count)
    }

    #[test]
    fn finds_what_remains_without_looking_at_everything() {
        const LENGTH: i64 = 600_000_000;
        let mut edit = footage(&[(LENGTH, &["Game"])]).unchanged();
        for piece in 1..100 {
            let all: Vec<_> = edit.items().into_iter().map(|(item, _)| item).collect();
            edit.split(&all, LENGTH / 100 * piece + piece * 1237);
        }
        // Every third piece is gone, and some are there twice.
        let pieces: Vec<_> = edit.items().into_iter().map(|(item, _)| item).collect();
        for (number, piece) in pieces.into_iter().enumerate() {
            match number % 3 {
                0 => edit.delete(&[piece], true),
                1 if number % 2 == 0 => drop(edit.duplicate(&[piece], true)),
                _ => {}
            }
        }
        let playlist = Playlist::new(&edit);
        assert!(playlist.parts().len() > 50);
        for rate in [600, 15_360, 90_000, 1_000_000] {
            // Recordings leave out pictures that did not change.
            let step = i64::from(rate) / 60;
            let ticks = (0..36_000).filter(|number| number % 11 != 3);
            let index = index(rate, ticks.map(|number| number * step), false);
            let amount = index.amount(&playlist);
            assert_eq!(amount, amount_by_hand(&index, &playlist), "at {rate}");
            assert!(amount.1 > 10_000.0);
        }
    }

    #[test]
    fn other_codecs_become_h264() {
        let playlist = Playlist::new(&footage(&[(10_000_000, &[])]).unchanged());
        let mut index = index(60, 0..600, false);
        index.size = (1921, 1081);
        index.codec = None;
        let settings = index.settings(&playlist);
        assert_eq!(settings.codec, VideoCodec::H264);
        assert_eq!((settings.width, settings.height), (1920, 1080));
    }
}
