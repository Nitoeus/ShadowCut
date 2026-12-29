//! Tells how large a new file will be, roughly, before it is written.

use shadowcut_media::{VideoCodec, VideoSettings};

use super::budget::Budget;
use super::sound::{heard_sounds, track_count};
use super::video::VideoIndex;
use super::{ExportOptions, FIRST_SHARE, planned, unchanged_clip};
use crate::edit::ClipEdit;
use crate::error::{EditorError, Result};
use crate::footage::Footage;
use crate::playlist::Playlist;

/// What a file will be.
#[derive(Clone, Copy, Debug)]
pub struct Estimate {
    pub bytes: u64,
    /// How the picture is encoded, or nothing if it stays as it is.
    pub video: Option<VideoSettings>,
}

/// Knows the pictures of the footage, so that new choices are judged quickly.
pub struct Estimator {
    footage: Footage,
    index: VideoIndex,
}

impl Estimator {
    pub fn read(footage: &Footage) -> Result<Self> {
        Ok(Self {
            footage: footage.clone(),
            index: VideoIndex::read(footage)?,
        })
    }

    pub fn codec(&self) -> Option<VideoCodec> {
        self.index.codec()
    }

    /// What the remaining pictures have now, in bits per second.
    pub fn bitrate(&self, edit: &ClipEdit) -> u64 {
        let playlist = Playlist::new(edit);
        let (bytes, _) = self.index.amount(&playlist);
        (bytes * 8.0 / seconds(&playlist)) as u64
    }

    pub fn estimate(&self, edit: &ClipEdit, options: &ExportOptions) -> Result<Estimate> {
        let playlist = Playlist::new(edit);
        let seconds = seconds(&playlist);
        let budget = match options.largest {
            None => None,
            Some(largest) => Some(
                Budget::new(edit.length(), planned(largest, FIRST_SHARE))
                    .ok_or(EditorError::TooLong)?,
            ),
        };
        let (original, count) = self.index.amount(&playlist);
        let is_copied = unchanged_clip(edit, &self.index, options).is_some_and(|clip| {
            (options.only_copy || self.index.can_be_copied(clip, &playlist.joined()))
                && budget.is_none_or(|budget| self.index.fits(&playlist, budget))
        });
        let (pictures, video) = if is_copied {
            (original, None)
        } else {
            let settings = self.index.settings_for(&playlist, options, budget)?;
            // Recordings leave out pictures that did not change.
            let fps = f64::from(settings.fps);
            let count = count.min(fps * seconds);
            let bytes = settings.bitrate as f64 / 8.0 / fps * count;
            (bytes, Some(settings))
        };
        let sound = budget.map_or_else(
            || {
                let heard = heard_sounds(&self.footage, edit).len();
                options.sound_bitrate * track_count(heard, options.sounds) as u64
            },
            |budget| budget.sound,
        );
        Ok(Estimate {
            bytes: (pictures + sound as f64 / 8.0 * seconds) as u64,
            video,
        })
    }
}

fn seconds(playlist: &Playlist) -> f64 {
    playlist.length().max(1) as f64 / 1e6
}
