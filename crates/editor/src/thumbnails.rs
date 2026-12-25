use shadowcut_media::{Area, Look, Picture, PictureReader};

use crate::error::Result;
use crate::footage::Footage;
use crate::video_source::{VideoSource, graphics_card};

/// Reads a small picture near each of these times, in microseconds.
///
/// The pictures are keyframes, because all others take much longer to decode.
/// `take` receives the number of the time and returns whether to continue.
pub fn read_thumbnails(
    footage: &Footage,
    times: &[i64],
    height: u32,
    mut take: impl FnMut(usize, Picture) -> bool,
) -> Result<()> {
    let gpu = graphics_card()?;
    let mut video = VideoSource::open(&gpu, footage)?;
    let size = (width_for(footage.info().size, height), height);
    let mut reader = PictureReader::new(&gpu.device, &gpu.context, size)?;
    let mut last: Option<Picture> = None;
    for (index, &time) in times.iter().enumerate() {
        if video.show_keyframe_before(time)?
            && let Some(frame) = video.current()
        {
            let area = Area::fitting(frame.size(), size);
            last = Some(reader.read(frame, area, Look::default())?);
        }
        if let Some(picture) = &last
            && !take(index, picture.clone())
        {
            break;
        }
    }
    Ok(())
}

fn width_for((width, height): (u32, u32), new_height: u32) -> u32 {
    (width * new_height / height.max(1)).max(1)
}
