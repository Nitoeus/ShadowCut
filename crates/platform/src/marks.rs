//! Moments that were marked during a recording.
//!
//! They are in a named stream of the video file. Windows keeps such a stream
//! with its file when that is renamed, moved, copied or deleted, so nothing has
//! to follow the file. Drives with FAT or exFAT do not have streams.

use std::ffi::OsString;
use std::fs::OpenOptions;
use std::io::{Error, ErrorKind, Result, Write};
use std::path::Path;

const STREAM: &str = ":ShadowCut.Marks";

fn stream_of(video: &Path) -> OsString {
    let mut name = video.as_os_str().to_owned();
    name.push(STREAM);
    name
}

/// Marks a time of a video, in microseconds. The video may still be written.
pub fn add_mark(video: &Path, micros: i64) -> Result<()> {
    // Windows would create an empty video for the stream.
    if !video.is_file() {
        return Err(Error::from(ErrorKind::NotFound));
    }
    let mut stream = OpenOptions::new()
        .append(true)
        .create(true)
        .open(stream_of(video))?;
    stream.write_all(format!("{micros}\n").as_bytes())
}

/// The marked times of a video in order, in microseconds.
pub fn marks_of(video: &Path) -> Vec<i64> {
    // Most videos have no marks, and then there is no stream.
    let text = std::fs::read_to_string(stream_of(video)).unwrap_or_default();
    let mut marks: Vec<i64> = text
        .lines()
        .filter_map(|line| line.parse().ok())
        .filter(|&micros| micros >= 0)
        .collect();
    marks.sort_unstable();
    marks.dedup();
    marks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_stay_with_a_file_that_moves() {
        let folder = std::env::temp_dir().join(format!("shadowcut-marks-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("Best")).unwrap();
        let video = folder.join("old.mp4");
        assert!(add_mark(&video, 1).is_err() && !video.exists());

        std::fs::write(&video, "video").unwrap();
        assert!(marks_of(&video).is_empty());
        for micros in [5_000_000, 1_250_000, 5_000_000] {
            add_mark(&video, micros).unwrap();
        }
        let moved = folder.join("Best").join("new.mp4");
        std::fs::rename(&video, &moved).unwrap();
        assert_eq!(marks_of(&moved), [1_250_000, 5_000_000]);
        assert_eq!(std::fs::read_to_string(&moved).unwrap(), "video");
        std::fs::remove_dir_all(folder).unwrap();
    }
}
