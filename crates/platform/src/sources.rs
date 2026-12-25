//! Which videos a new one was cut from.
//!
//! Kept in a named stream of the new video, like the marks. The older videos
//! are recognized by their size and the time of their last change, which both
//! stay when Windows renames or moves a file.

use std::ffi::OsString;
use std::fs::Metadata;
use std::io::Result;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};

const STREAM: &str = ":ShadowCut.Sources";

/// Tells a video apart from all others.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct VideoId {
    size: u64,
    /// In steps of 100 nanoseconds.
    changed: u64,
}

impl VideoId {
    pub fn of(metadata: &Metadata) -> Self {
        Self {
            size: metadata.file_size(),
            changed: metadata.last_write_time(),
        }
    }

    fn read(line: &str) -> Option<Self> {
        let (size, changed) = line.split_once(' ')?;
        Some(Self {
            size: size.parse().ok()?,
            changed: changed.parse().ok()?,
        })
    }
}

fn stream_of(video: &Path) -> OsString {
    let mut name = video.as_os_str().to_owned();
    name.push(STREAM);
    name
}

/// Remembers in a finished video what it was cut from.
pub fn set_sources(video: &Path, sources: &[PathBuf]) -> Result<()> {
    // Windows would create an empty video for the stream.
    std::fs::metadata(video)?;
    let mut text = String::new();
    for source in sources {
        let id = VideoId::of(&std::fs::metadata(source)?);
        text.push_str(&format!("{} {}\n", id.size, id.changed));
    }
    std::fs::write(stream_of(video), text)
}

/// What a video was cut from, or nothing if that is not known.
pub fn sources_of(video: &Path) -> Vec<VideoId> {
    let text = std::fs::read_to_string(stream_of(video)).unwrap_or_default();
    text.lines().filter_map(VideoId::read).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_a_source_that_was_renamed() {
        let folder = std::env::temp_dir().join(format!("shadowcut-sources-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = |name: &str| folder.join(name);
        std::fs::write(path("old.mp4"), "a long video").unwrap();
        assert!(set_sources(&path("cut.mp4"), &[path("old.mp4")]).is_err());
        assert!(!path("cut.mp4").exists());

        std::fs::write(path("cut.mp4"), "video").unwrap();
        assert!(sources_of(&path("cut.mp4")).is_empty());
        set_sources(&path("cut.mp4"), &[path("old.mp4")]).unwrap();
        std::fs::rename(path("old.mp4"), path("new.mp4")).unwrap();
        std::fs::rename(path("cut.mp4"), path("best.mp4")).unwrap();

        let id = |name: &str| VideoId::of(&std::fs::metadata(path(name)).unwrap());
        assert_eq!(sources_of(&path("best.mp4")), [id("new.mp4")]);
        assert_ne!(id("best.mp4"), id("new.mp4"));
        assert_eq!(std::fs::read_to_string(path("best.mp4")).unwrap(), "video");
        std::fs::remove_dir_all(folder).unwrap();
    }
}
