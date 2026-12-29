//! Watches the room for clips. Nothing is ever deleted.

use std::path::Path;
use std::time::{Duration, Instant};

use shadowcut_config::{CUT, RECORDING, REPLAY, Settings};
use shadowcut_platform::free_space;
use shadowcut_protocol::NoticeKind;

const INTERVAL: Duration = Duration::from_secs(60);
/// The message about a saved clip stays visible for so long.
const AFTER_CLIP: Duration = Duration::from_secs(9);
const GIGABYTE: u64 = 1 << 30;
/// About twenty minutes of a recording.
const LOW: u64 = 5 * GIGABYTE;
/// Clips are in the folder of their game.
const DEEPEST: usize = 3;

#[derive(Default)]
pub struct StorageWatch {
    next: Option<Instant>,
    is_low: bool,
    is_over: bool,
}

impl StorageWatch {
    /// Looks again soon, because there is a new clip.
    pub fn clip_saved(&mut self) {
        self.next = Some(Instant::now() + AFTER_CLIP);
    }

    /// What the user must know now, with the size it is about. The same is only
    /// told again after it was fine in the meantime.
    pub fn check(&mut self, settings: &Settings) -> Option<(NoticeKind, u64)> {
        let now = Instant::now();
        if self.next.is_some_and(|next| now < next) {
            return None;
        }
        self.next = Some(now + INTERVAL);
        let folder = &settings.output_folder;
        let limit = settings.clips_limit_gb;
        let used = limit.map(|_| size_of_clips(folder, DEEPEST));
        self.judge(free_space(folder), used, limit)
    }

    fn judge(
        &mut self,
        free: Option<u64>,
        used: Option<u64>,
        limit: Option<u32>,
    ) -> Option<(NoticeKind, u64)> {
        let low = free.filter(|&free| free < LOW);
        let was_low = std::mem::replace(&mut self.is_low, low.is_some());
        if let Some(free) = low.filter(|_| !was_low) {
            return Some((NoticeKind::DiskLow, free));
        }
        let limit = limit.map(|limit| u64::from(limit) * GIGABYTE);
        let over = used.filter(|&used| limit.is_some_and(|limit| used > limit));
        let was_over = std::mem::replace(&mut self.is_over, over.is_some());
        let used = over.filter(|_| !was_over)?;
        Some((NoticeKind::ClipsLimit, used))
    }
}

/// The folder may also have files that are no clips.
fn size_of_clips(folder: &Path, depth: usize) -> u64 {
    // What cannot be read cannot be counted either.
    let Ok(entries) = std::fs::read_dir(folder) else {
        return 0;
    };
    let sizes = entries.flatten().map(|entry| match entry.metadata() {
        Ok(data) if data.is_dir() && depth > 1 => size_of_clips(&entry.path(), depth - 1),
        Ok(data) if data.is_file() && is_clip(&entry.path()) => data.len(),
        _ => 0,
    });
    sizes.sum()
}

fn is_clip(path: &Path) -> bool {
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    path.extension().is_some_and(|extension| extension == "mp4")
        && [RECORDING, REPLAY, CUT]
            .iter()
            .any(|kind| name.contains(&format!(" {kind}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_every_problem_once() {
        let mut watch = StorageWatch::default();
        let plenty = Some(100 * GIGABYTE);
        assert_eq!(watch.judge(plenty, None, None), None);
        let low = Some((NoticeKind::DiskLow, GIGABYTE));
        assert_eq!(watch.judge(Some(GIGABYTE), None, None), low);
        assert_eq!(watch.judge(Some(GIGABYTE), None, None), None);
        assert_eq!(watch.judge(plenty, None, None), None);
        assert_eq!(watch.judge(Some(GIGABYTE), None, None), low);

        let used = Some(11 * GIGABYTE);
        let over = Some((NoticeKind::ClipsLimit, 11 * GIGABYTE));
        assert_eq!(watch.judge(plenty, used, Some(10)), over);
        assert_eq!(watch.judge(plenty, used, Some(10)), None);
        assert_eq!(watch.judge(plenty, used, Some(20)), None);
        assert_eq!(watch.judge(plenty, used, Some(10)), over);
    }

    #[test]
    fn counts_only_clips() {
        let folder = std::env::temp_dir().join(format!("shadowcut-size-{}", std::process::id()));
        let game = folder.join("Portal");
        std::fs::create_dir_all(&game).unwrap();
        let clip = format!("Portal 2026-12-22 21.15.04 {REPLAY}.mp4");
        std::fs::write(game.join(clip), "12345").unwrap();
        std::fs::write(folder.join("Holiday.mp4"), "123").unwrap();
        assert_eq!(size_of_clips(&folder, DEEPEST), 5);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
