//! Writes the new clip to a file.

mod budget;
mod estimate;
mod limits;
mod quality;
mod sound;
mod sound_file;
mod video;
mod video_index;

use std::path::Path;

use shadowcut_media::Mp4Writer;

use crate::edit::ClipEdit;
use crate::error::{EditorError, Result};
use crate::footage::Footage;
use crate::piece::Item;
use crate::playlist::Playlist;
use crate::spans::Span;
use budget::Budget;
pub use estimate::{Estimate, Estimator};
pub use limits::Limits;
pub use quality::Quality;
use sound::SoundExport;
pub use sound_file::{SoundFileOptions, export_sounds};
use video::VideoExport;
use video_index::VideoIndex;

/// The first track of every file.
const VIDEO_TRACK: usize = 0;
/// Microseconds that are written of one track before the others follow. Players
/// and the writer itself expect them close together.
const STEP: i64 = 250_000;
/// How much of the largest size is planned at first. Encoders only come close to
/// what they are told.
const FIRST_SHARE: f64 = 0.95;
/// A file that is still too large is written again, with less planned.
const ATTEMPTS: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoundLayout {
    /// All sounds in one track, because most players only play the first one.
    Mixed,
    /// Every sound in its own track, for other editors.
    Separate,
}

#[derive(Clone, Debug)]
pub struct ExportOptions {
    pub sounds: SoundLayout,
    /// The name of the track if there is only one.
    pub mixed_name: String,
    /// Copies the picture without any loss. Parts then start at the keyframe
    /// before, which is up to one second earlier. Needs [`can_copy`].
    pub only_copy: bool,
    /// The file must not have more bytes, whatever that costs in quality. Needs
    /// [`can_fit`].
    pub largest: Option<u64>,
    /// Larger or faster pictures are encoded again.
    pub limits: Limits,
    /// Ignored with a largest size, which decides that itself.
    pub quality: Quality,
    /// Bits per second of every track, unless there is a largest size.
    pub sound_bitrate: u64,
}

impl ExportOptions {
    /// More than the recordings have, because encoding twice costs quality.
    pub const SOUND_BITRATE: u64 = 256_000;

    fn quality(&self) -> Quality {
        match self.largest {
            Some(_) => Quality::default(),
            None => self.quality,
        }
    }
}

/// Whether the picture can stay as it is. Zooms and styles change it, and
/// different clips may not have the same format. [`Estimator::can_copy`] also
/// knows the files.
pub fn can_copy(edit: &ClipEdit) -> bool {
    let is_plain = edit.pictures().iter().all(|piece| piece.style.is_plain());
    edit.only_clip().is_some() && is_plain && !edit.has_visible_zoom()
}

/// The clip whose picture can stay as it is. Clips of other programs may have an
/// order of pictures that cannot be written.
fn copyable_clip(edit: &ClipEdit, index: &VideoIndex) -> Option<usize> {
    let clip = edit.only_clip().filter(|_| can_copy(edit))?;
    (!index.is_reordered(clip)).then_some(clip)
}

/// The same with these options.
fn unchanged_clip(edit: &ClipEdit, index: &VideoIndex, options: &ExportOptions) -> Option<usize> {
    let changes = index.exceeds(options.limits) || options.quality().change(index.codec());
    copyable_clip(edit, index).filter(|_| !changes)
}

/// Whether a clip of this many microseconds can be recognized in a file of this
/// many bytes.
pub fn can_fit(length: i64, largest: u64) -> bool {
    Budget::new(length, planned(largest, FIRST_SHARE)).is_some()
}

fn planned(largest: u64, share: f64) -> u64 {
    (largest as f64 * share) as u64
}

/// Creates `target`. `progress` receives values up to 1 and returns whether to
/// continue. Nothing is left behind after an error.
pub fn export(
    source: &Footage,
    edit: &ClipEdit,
    options: &ExportOptions,
    target: &Path,
    mut progress: impl FnMut(f32) -> bool,
) -> Result<()> {
    let result = match options.largest {
        None => write(source, edit, options, None, target, &mut progress),
        Some(largest) => write_fitting(source, edit, options, largest, target, &mut progress),
    };
    if result.is_err() {
        // There is nothing to remove if the file could not even be created.
        let _ = std::fs::remove_file(target);
    }
    result
}

fn write_fitting(
    source: &Footage,
    edit: &ClipEdit,
    options: &ExportOptions,
    largest: u64,
    target: &Path,
    progress: &mut impl FnMut(f32) -> bool,
) -> Result<()> {
    let mut share = FIRST_SHARE;
    for _ in 0..ATTEMPTS {
        let budget =
            Budget::new(edit.length(), planned(largest, share)).ok_or(EditorError::TooLong)?;
        write(source, edit, options, Some(budget), target, progress)?;
        let size = std::fs::metadata(target).map_err(EditorError::Size)?.len();
        if size <= largest {
            return Ok(());
        }
        share *= largest as f64 / size as f64 * FIRST_SHARE;
    }
    Err(EditorError::TooLong)
}

fn write(
    source: &Footage,
    edit: &ClipEdit,
    options: &ExportOptions,
    budget: Option<Budget>,
    target: &Path,
    progress: &mut impl FnMut(f32) -> bool,
) -> Result<()> {
    let index = VideoIndex::read(source)?;
    let clip = unchanged_clip(edit, &index, options);
    let edit = match clip {
        Some(clip) if options.only_copy => {
            &from_keyframes(edit, |time| index.keyframe_before(clip, time))
        }
        _ => edit,
    };
    let playlist = Playlist::new(edit);
    let mut video = VideoExport::open(source, &index, &playlist, clip, (options, budget))?;
    let mut sound = SoundExport::open(source, edit, options, budget)?;
    let mut tracks = vec![video.format()?];
    tracks.extend(sound.formats()?);
    let mut writer = Mp4Writer::create(target, &tracks)?;
    let length = playlist.length();
    let mut time = 0;
    while time < length {
        time = (time + STEP).min(length);
        video.write_until(time, &mut writer)?;
        sound.write_until(time, &mut writer)?;
        if !progress(time as f32 / length as f32) {
            return Err(EditorError::Cancelled);
        }
    }
    video.finish(&mut writer)?;
    sound.finish(&mut writer)?;
    Ok(writer.finish()?)
}

/// Moves the start of every picture back to a keyframe, or to where the picture
/// before it ends.
fn from_keyframes(edit: &ClipEdit, keyframe_before: impl Fn(i64) -> i64) -> ClipEdit {
    let mut edit = edit.clone();
    let mut before: Option<Span> = None;
    for index in 0..edit.pictures().len() {
        let Some((span, piece)) = edit.placed().nth(index) else {
            break;
        };
        let (item, source) = (Item::Picture(piece.id), piece.source);
        let keyframe = keyframe_before(source.start);
        let start = before
            .filter(|before| before.contains(keyframe) && before.end <= source.start)
            .map_or(keyframe, |before| before.end);
        edit.trim(item, false, span.start + start - source.start, true);
        before = Some(Span { start, ..source });
    }
    edit
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::footage::testing::footage;

    #[test]
    fn encodes_pictures_that_look_different() {
        let mut edit = footage(&[(9_000_000, &["Game"])]).unchanged();
        assert!(can_copy(&edit));
        let id = edit.pictures()[0].id;
        edit.for_pictures(&[id], |piece| piece.style.colors.contrast = 0.1);
        assert!(!can_copy(&edit));
        edit.for_pictures(&[id], |piece| piece.style.colors.contrast = 0.0);
        assert!(can_copy(&edit));
    }

    #[test]
    fn starts_at_keyframes() {
        const SECOND: i64 = 1_000_000;
        let mut edit = footage(&[(30 * SECOND, &["Game"])]).unchanged();
        for time in [5, 12, 14, 18, 27] {
            let all: Vec<_> = edit.items().into_iter().map(|(item, _)| item).collect();
            edit.split(&all, time * SECOND);
        }
        let removed: Vec<_> = [0, 2, 4]
            .map(|index| Item::Picture(edit.pictures()[index].id))
            .into();
        edit.delete(&edit.with_linked(&removed), true);

        let copied = from_keyframes(&edit, |time| time / (10 * SECOND) * 10 * SECOND);
        let seconds = |span: Span| (span.start / SECOND, span.end / SECOND);
        let sources: Vec<_> = copied
            .pictures()
            .iter()
            .map(|piece| seconds(piece.source))
            .collect();
        assert_eq!(sources, [(0, 12), (12, 18), (20, 30)]);
        let sounds: Vec<_> = copied.tracks[0]
            .pieces
            .iter()
            .map(|piece| (seconds(piece.span()), seconds(piece.source)))
            .collect();
        assert_eq!(
            sounds,
            [
                ((0, 12), (0, 12)),
                ((12, 18), (12, 18)),
                ((18, 28), (20, 30))
            ]
        );
    }
}
