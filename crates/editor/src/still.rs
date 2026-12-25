use std::path::Path;

use shadowcut_media::{PictureReader, write_png};

use crate::edit::ClipEdit;
use crate::error::{EditorError, Result};
use crate::footage::Footage;
use crate::playlist::Playlist;
use crate::video_source::{VideoSource, graphics_card};

/// Saves the picture at a time of the timeline as a PNG file, in full size and
/// as the new clip shows it.
pub fn save_still(footage: &Footage, edit: &ClipEdit, time: i64, target: &Path) -> Result<()> {
    let gpu = graphics_card()?;
    let size = footage.info().size;
    let mut video = VideoSource::open(&gpu, footage)?;
    let playlist = Playlist::new(edit);
    let (part, source) = playlist.at(time).ok_or(EditorError::NoVideo)?;
    video.show(source)?;
    let frame = video.current().ok_or(EditorError::NoVideo)?;
    let (area, look) = part.shown_at(source);
    let area = look.fitting(frame.size(), size).part(area);
    let mut reader = PictureReader::new(&gpu.device, &gpu.context, size)?;
    Ok(write_png(&reader.read(frame, area, look)?, target)?)
}
