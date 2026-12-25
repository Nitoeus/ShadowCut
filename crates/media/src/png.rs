use std::path::Path;
use std::ptr;

use ffmpeg_sys_next as ff;

use crate::error::{MediaError, Result, check};
use crate::ffmpeg::{CodecContext, Frame, Packet, rational};
use crate::picture_reader::Picture;

/// Saves a picture without any loss.
pub fn write_png(picture: &Picture, path: &Path) -> Result<()> {
    let (mut context, encoder) = CodecContext::for_encoder(c"png", "PNG")?;
    let frame = Frame::new()?;
    let (width, height) = (picture.width as i32, picture.height as i32);
    // SAFETY: both objects are valid, and the frame gets its own memory with
    // `linesize` bytes for each of its rows.
    unsafe {
        let raw = context.as_ptr();
        (*raw).width = width;
        (*raw).height = height;
        (*raw).pix_fmt = ff::AVPixelFormat::AV_PIX_FMT_RGB24;
        (*raw).time_base = rational(1, 1);
        check(
            ff::avcodec_open2(raw, encoder, ptr::null_mut()),
            "prepare the picture",
        )?;
        let target = frame.as_ptr();
        (*target).width = width;
        (*target).height = height;
        (*target).format = ff::AVPixelFormat::AV_PIX_FMT_RGB24 as i32;
        check(ff::av_frame_get_buffer(target, 0), "prepare the picture")?;
        let row_length = (*target).linesize[0] as usize;
        for (index, row) in picture
            .pixels
            .chunks_exact(picture.width as usize)
            .take(picture.height as usize)
            .enumerate()
        {
            let row = row.as_flattened();
            let start = (*target).data[0].add(index * row_length);
            ptr::copy_nonoverlapping(row.as_ptr(), start, row.len());
        }
        context.send(target)?;
        context.send(ptr::null())?;
    }
    let mut packet = Packet::new()?;
    if !context.receive(&mut packet)? {
        return Err(MediaError::Unsupported("a picture that cannot be saved"));
    }
    // SAFETY: the encoder just filled in the packet.
    let bytes = unsafe {
        let packet = packet.as_ptr();
        std::slice::from_raw_parts((*packet).data, (*packet).size as usize)
    };
    Ok(std::fs::write(path, bytes)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_a_png_file_of_the_right_size() {
        let picture = Picture {
            width: 5,
            height: 3,
            pixels: vec![[10, 200, 30]; 15],
        };
        let path = std::env::temp_dir().join(format!("shadowcut-{}.png", std::process::id()));
        write_png(&picture, &path).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        assert_eq!(bytes[..8], *b"\x89PNG\r\n\x1a\n");
        assert_eq!(bytes[16..24], [0, 0, 0, 5, 0, 0, 0, 3]);
    }
}
