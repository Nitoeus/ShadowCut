use std::path::PathBuf;

use anyhow::Result;
use shadowcut_capture::Display;
use shadowcut_engine::{AudioTrack, FrameCounts, Session, SessionSettings};
use shadowcut_media::VideoSettings;

#[derive(Clone, Debug)]
pub struct RecordingSettings {
    pub output: PathBuf,
    pub video: VideoSettings,
    pub tracks: Vec<AudioTrack>,
    pub show_cursor: bool,
}

/// A session that records into one file from start to end.
pub struct Recorder(Session);

impl Recorder {
    pub fn start(display: &Display, settings: &RecordingSettings) -> Result<Self> {
        let session = Session::start(
            display,
            &SessionSettings {
                video: settings.video,
                tracks: settings.tracks.clone(),
                left_out: Vec::new(),
                mix_name: "All sounds".to_owned(),
                show_cursor: settings.show_cursor,
                replay: None,
            },
        )?;
        session.start_recording(&settings.output)?;
        Ok(Self(session))
    }

    pub fn frames(&self) -> FrameCounts {
        self.0.frames()
    }

    pub fn stop(self) -> Result<()> {
        self.0.stop_recording()?;
        for problem in self.0.take_problems() {
            println!("Problem: {problem}");
        }
        self.0.stop()?;
        Ok(())
    }
}
