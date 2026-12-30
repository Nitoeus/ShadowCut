use std::path::{Path, PathBuf};
use std::time::Duration;

use shadowcut_capture::{Display, GpuDevice};
use shadowcut_media::VideoSettings;
use shadowcut_platform::time_since_boot;

use crate::audio_pipeline::{
    AudioPipeline, AudioTrack, LONGEST_DELAY, PreparedAudio, TRACK_BITRATE, track_count,
};
use crate::error::{EngineError, Result};
use crate::outputs::Outputs;
use crate::replay::{ReplayBuffer, ReplaySettings};
use crate::router::TrackSource;
use crate::routing::AppFilter;
use crate::video_pipeline::{FrameCounts, PreparedVideo, VideoPipeline};

/// The first track of every file.
pub(crate) const VIDEO_TRACK: usize = 0;

#[derive(Clone, Debug)]
pub struct SessionSettings {
    pub video: VideoSettings,
    pub tracks: Vec<AudioTrack>,
    /// Apps that are not recorded at all, not even with all others.
    pub left_out: Vec<AppFilter>,
    /// The name of the first sound track, which contains all others.
    pub mix_name: String,
    pub show_cursor: bool,
    pub replay: Option<ReplaySettings>,
}

/// Captures and encodes a monitor with separate audio tracks.
///
/// Recordings and saved replays share the same encoded data, so using both
/// together does not cost more than using one.
pub struct Session {
    start: Duration,
    video: VideoPipeline,
    audio: AudioPipeline,
    outputs: Outputs,
    /// The tracks of chosen apps, with their names.
    apps: Vec<(usize, String)>,
}

impl Session {
    pub fn start(display: &Display, settings: &SessionSettings) -> Result<Self> {
        let bitrate = settings.video.peak_bitrate()
            + TRACK_BITRATE * track_count(settings.tracks.len()) as u64;
        // A full disk is noticed before the graphics card has any work.
        let replay = settings
            .replay
            .as_ref()
            .map(|replay| ReplayBuffer::new(replay, bitrate).map_err(EngineError::ReplayStorage))
            .transpose()?;
        let gpu = GpuDevice::for_display(display)?;
        let video = PreparedVideo::new(&gpu, &settings.video)?;
        let audio = PreparedAudio::new(&settings.tracks, &settings.mix_name)?;

        let mut formats = vec![video.format()?];
        formats.extend(audio.formats()?);
        let outputs = Outputs::new(formats, replay);

        let tracks = settings.tracks.iter().enumerate();
        let apps = tracks
            .filter(|(_, track)| matches!(track.source, TrackSource::Apps(AppFilter::Named(_))))
            .map(|(index, track)| (index, track.name.clone()))
            .collect();

        let start = time_since_boot();
        let left_out = settings.left_out.clone();
        let audio = audio.start(left_out, start, VIDEO_TRACK + 1, &outputs);
        let video = video.start(&gpu, display, settings.show_cursor, start, &outputs)?;
        Ok(Self {
            start,
            video,
            audio,
            outputs,
            apps,
        })
    }

    /// Turns false when capturing or encoding failed. [`stop`](Self::stop) then
    /// returns the reason.
    pub fn is_running(&self) -> bool {
        self.video.is_running() && self.audio.is_running()
    }

    /// How capturing is going so far.
    pub fn frames(&self) -> FrameCounts {
        self.video.counts()
    }

    /// Chosen apps, and whether they made a sound during the last `length`.
    pub fn heard_apps(&self, length: Duration) -> Vec<(&str, bool)> {
        let since = self.elapsed().saturating_sub(length);
        let apps = self.apps.iter();
        apps.map(|(track, name)| (name.as_str(), self.audio.was_heard(*track, since)))
            .collect()
    }

    /// Problems since the last call that did not stop the session.
    pub fn take_problems(&self) -> Vec<EngineError> {
        self.outputs.take_problems()
    }

    pub fn is_recording(&self) -> bool {
        self.outputs.is_recording()
    }

    pub fn start_recording(&self, path: &Path) -> Result<()> {
        self.outputs.start_file(path)
    }

    /// The file of the recording, and where in it a moment is, in microseconds.
    /// The moment counts from the start of Windows, like [`time_since_boot`].
    pub fn place_in_recording(&self, moment: Duration) -> Result<(PathBuf, i64)> {
        self.outputs
            .place_in_file(moment.saturating_sub(self.start))
            .ok_or(EngineError::NotRecording)
    }

    /// Completes the recording and returns its path.
    pub fn stop_recording(&self) -> Result<PathBuf> {
        self.outputs.stop_file(self.elapsed())
    }

    /// Saves the last `length` and returns how much there really was.
    pub fn save_replay(&self, path: &Path, length: Duration) -> Result<Duration> {
        let end = self.elapsed();
        // The newest sound still has to be encoded.
        std::thread::sleep(LONGEST_DELAY);
        self.outputs.save_replay(path, end, length)
    }

    pub fn stop(self) -> Result<FrameCounts> {
        let recording = if self.is_recording() {
            self.stop_recording().map(drop)
        } else {
            Ok(())
        };
        let end = time_since_boot();
        // Stop everything even if one of the parts failed.
        let frames = self.video.stop();
        let audio = self.audio.stop(end);
        recording?;
        audio?;
        frames
    }

    fn elapsed(&self) -> Duration {
        time_since_boot() - self.start
    }
}
