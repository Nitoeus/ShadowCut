use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use shadowcut_media::{EncodedPacket, Mp4Writer, TrackFormat};

use crate::VIDEO_TRACK;
use crate::gap::was_asleep;

const MICROS_PER_SECOND: i64 = 1_000_000;

/// A recording that may start and stop while the session keeps running.
pub(crate) struct RecordingFile {
    path: PathBuf,
    writer: Mp4Writer,
    tracks: Arc<Vec<TrackFormat>>,
    span: Span,
}

impl RecordingFile {
    pub fn create(path: &Path, tracks: &Arc<Vec<TrackFormat>>) -> shadowcut_media::Result<Self> {
        Ok(Self {
            path: path.to_owned(),
            writer: Mp4Writer::create(path, tracks)?,
            tracks: Arc::clone(tracks),
            span: Span::new(tracks.len()),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Where a time, which counts from the session's start, is in the file.
    pub fn place_of(&self, time: Duration) -> i64 {
        self.span.place_of(time.as_micros() as i64)
    }

    /// Ignores packets after this time, which counts from the session's start.
    pub fn end_at(&mut self, end: Duration) {
        self.span.end_at(end.as_micros() as i64);
    }

    /// Whether all sound up to the end has arrived. Video always arrives earlier.
    pub fn is_complete(&self) -> bool {
        self.span
            .ended
            .iter()
            .enumerate()
            .all(|(track, ended)| track == VIDEO_TRACK || *ended)
    }

    pub fn write(
        &mut self,
        track: usize,
        micros: i64,
        packet: &EncodedPacket<'_>,
    ) -> shadowcut_media::Result<()> {
        let Some(start) = self.span.start_for(track, micros, packet.keyframe) else {
            return Ok(());
        };
        let shift = self.tracks[track].ticks(start);
        self.writer.write(track, &packet.earlier_by(shift))
    }

    pub fn finish(self) -> shadowcut_media::Result<()> {
        self.writer.finish()
    }
}

/// Decides which packets belong to the file. All times are in microseconds.
struct Span {
    start: Option<i64>,
    end: Option<i64>,
    /// The latest packet of all tracks so far.
    newest: Option<i64>,
    ended: Vec<bool>,
}

impl Span {
    fn new(tracks: usize) -> Self {
        Self {
            start: None,
            end: None,
            newest: None,
            ended: vec![false; tracks],
        }
    }

    /// Never extends a file that has ended already.
    fn end_at(&mut self, end: i64) {
        self.end = Some(self.end.map_or(end, |earlier| earlier.min(end)));
    }

    /// Ends the file where the computer fell asleep. The picture goes on after
    /// waking up, and would follow hours of nothing. Without sleep there are no
    /// long gaps, because even a still screen is encoded again and again.
    fn notice_sleep(&mut self, micros: i64) {
        let newest = self.newest.unwrap_or(micros);
        if was_asleep(newest, micros, MICROS_PER_SECOND) {
            self.end_at(newest);
            self.ended.fill(true);
        }
        self.newest = Some(newest.max(micros));
    }

    /// The file only starts with the first picture that can be shown alone.
    fn place_of(&self, micros: i64) -> i64 {
        self.start.map_or(0, |start| (micros - start).max(0))
    }

    /// Returns the start of the file, or `None` if the packet is not part of it.
    fn start_for(&mut self, track: usize, micros: i64, keyframe: bool) -> Option<i64> {
        self.notice_sleep(micros);
        if self.end.is_some_and(|end| micros >= end) {
            self.ended[track] = true;
            return None;
        }
        if self.start.is_none() && track == VIDEO_TRACK && keyframe {
            self.start = Some(micros);
        }
        self.start.filter(|&start| micros >= start)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AUDIO: usize = 1;

    #[test]
    fn starts_with_the_first_keyframe() {
        let mut span = Span::new(2);
        assert_eq!(span.start_for(VIDEO_TRACK, 100, false), None);
        assert_eq!(span.start_for(AUDIO, 150, true), None);
        assert_eq!(span.start_for(VIDEO_TRACK, 200, true), Some(200));
        assert_eq!(span.start_for(AUDIO, 180, true), None);
        assert_eq!(span.start_for(AUDIO, 220, true), Some(200));
    }

    #[test]
    fn places_count_from_the_start_of_the_file() {
        let mut span = Span::new(1);
        assert_eq!(span.place_of(150), 0);
        span.start_for(VIDEO_TRACK, 200, true);
        assert_eq!(span.place_of(150), 0);
        assert_eq!(span.place_of(950), 750);
    }

    #[test]
    fn ends_every_track_on_its_own() {
        let mut span = Span::new(2);
        span.start_for(VIDEO_TRACK, 0, true);
        span.end_at(1000);
        assert_eq!(span.start_for(VIDEO_TRACK, 1000, false), None);
        assert_eq!(span.ended, [true, false]);
        assert_eq!(span.start_for(AUDIO, 900, true), Some(0));
        assert_eq!(span.start_for(AUDIO, 1010, true), None);
        assert_eq!(span.ended, [true, true]);
    }

    #[test]
    fn ends_where_the_computer_fell_asleep() {
        const HOUR: i64 = 3600 * MICROS_PER_SECOND;
        let mut span = Span::new(2);
        span.start_for(VIDEO_TRACK, 0, true);
        span.start_for(AUDIO, 900, true);
        span.start_for(VIDEO_TRACK, 1000, false);
        // The picture is the first to go on after waking up.
        assert_eq!(span.start_for(VIDEO_TRACK, HOUR, true), None);
        assert_eq!(span.ended, [true, true]);
        assert_eq!(span.start_for(VIDEO_TRACK, HOUR + 1000, true), None);
        // Stopping the recording later does not bring that time back.
        span.end_at(2 * HOUR);
        assert_eq!(span.end, Some(1000));
        assert_eq!(span.start_for(AUDIO, HOUR + 2000, true), None);
    }
}
