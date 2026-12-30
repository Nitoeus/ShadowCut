use crate::error::Result;
use crate::reader::MediaReader;

/// Pictures that are looked at. If there is another order anywhere, already the
/// first one is shown later than it is decoded. The others are only for files
/// that are unusual.
const EXAMINED: usize = 60;

impl MediaReader {
    /// Whether pictures of a track are stored before others that are shown
    /// earlier. Other programs save space that way, with B-frames. Recordings of
    /// ShadowCut never do.
    ///
    /// Reads the start of the file, so nothing else can be read afterwards.
    pub fn reorders_pictures(mut self, track: usize) -> Result<bool> {
        // SAFETY: the stream belongs to this context.
        let delay = unsafe { (*(*self.stream(track)).codecpar).video_delay };
        Ok(delay > 0 || self.shows_later(track)?)
    }

    /// Whether pictures are shown later than they are decoded. Not every file with
    /// another order tells the delay.
    fn shows_later(&mut self, track: usize) -> Result<bool> {
        self.select(&[track]);
        for _ in 0..EXAMINED {
            if self.read()?.is_none() {
                break;
            }
            let packet = self.packet();
            if packet.pts != packet.dts {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Folder, TestVideo};

    #[test]
    fn notices_pictures_in_another_order() {
        let folder = Folder::new("order");
        let path = folder.file("other.mp4");
        TestVideo::encode(2).save_with_ffmpeg(&path);
        let open = || MediaReader::open(&path).unwrap();
        assert!(open().shows_later(0).unwrap());
        assert!(open().reorders_pictures(0).unwrap());
    }

    #[test]
    fn own_files_keep_the_order() {
        let folder = Folder::new("own-order");
        let path = folder.file("own.mp4");
        let video = TestVideo::encode(0);
        video.save(&path);
        let reader = MediaReader::open(&path).unwrap();
        let clock = reader.format(0).unwrap().clock();
        let times: Vec<_> = reader
            .frames(0)
            .iter()
            .map(|frame| clock.micros(frame.ticks))
            .collect();
        assert_eq!(times, video.times());
        assert_eq!(reader.size(0), video.size());
        assert!(!reader.reorders_pictures(0).unwrap());
    }
}
