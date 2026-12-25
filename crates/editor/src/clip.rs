use std::path::Path;

use shadowcut_media::{MediaReader, frame_rate};

use crate::error::{EditorError, Result};

/// Irregular files would otherwise claim rates that no monitor has.
pub(crate) const HIGHEST_FPS: u32 = 240;

/// What the editor shows about a clip before anything is decoded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipInfo {
    /// In microseconds.
    pub length: i64,
    /// Width and height of the picture.
    pub size: (u32, u32),
    /// Pictures per second.
    pub fps: u32,
    /// The names of all sounds, if they have one.
    pub sounds: Vec<Option<String>>,
}

impl ClipInfo {
    /// How long one picture is shown, in microseconds.
    pub fn frame_length(&self) -> i64 {
        1_000_000 / i64::from(self.fps.max(1))
    }

    pub fn read(path: &Path) -> Result<Self> {
        let reader = MediaReader::open(path)?;
        let video = reader.video_track().ok_or(EditorError::NoVideo)?;
        if reader.length() <= 0 {
            return Err(EditorError::NoVideo);
        }
        Ok(Self {
            length: reader.length(),
            size: reader.size(video),
            fps: frame_rate(
                &reader.frames(video),
                reader.format(video)?.ticks_per_second(),
                HIGHEST_FPS,
            ),
            sounds: reader
                .separate_sounds()
                .into_iter()
                .map(|track| reader.name(track))
                .collect(),
        })
    }
}
