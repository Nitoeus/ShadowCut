//! The kinds of clips, in the order of the window.

use crate::clip_files::{ClipFile, ClipKind};

/// They follow 0, which stands for all kinds.
const KINDS: [ClipKind; 3] = [ClipKind::Replay, ClipKind::Recording, ClipKind::Edited];

/// How many clips there are, and how many of each kind.
pub fn count(files: &[ClipFile], clips: &[usize]) -> Vec<i32> {
    let of_kind = |kind| clips.iter().filter(move |&&clip| files[clip].kind == kind);
    let counts = KINDS.map(|kind| of_kind(kind).count() as i32);
    std::iter::once(clips.len() as i32).chain(counts).collect()
}

/// Leaves only the clips of the kind with this number.
pub fn keep(files: &[ClipFile], clips: &mut Vec<usize>, number: i32) {
    let index = usize::try_from(number - 1).ok();
    if let Some(kind) = index.and_then(|index| KINDS.get(index)) {
        clips.retain(|&clip| files[clip].kind == *kind);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_and_filters_like_the_window() {
        let files = [
            ClipKind::Edited,
            ClipKind::Replay,
            ClipKind::Unknown,
            ClipKind::Replay,
        ]
        .map(|kind| ClipFile {
            path: "a.mp4".into(),
            kind,
            game: String::new(),
            title: String::new(),
            modified: std::time::SystemTime::UNIX_EPOCH,
            size: 1,
        });
        assert_eq!(count(&files, &[0, 1, 2, 3]), [4, 2, 0, 1]);
        let kept = |number| {
            let mut clips = vec![3, 2, 1, 0];
            keep(&files, &mut clips, number);
            clips
        };
        assert_eq!(kept(0), [3, 2, 1, 0]);
        assert_eq!(kept(1), [3, 1]);
        assert!(kept(2).is_empty());
        assert_eq!(kept(3), [0]);
    }
}
