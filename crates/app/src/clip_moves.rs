//! Moves clips between folders, and back again.

use std::path::{Path, PathBuf};

use anyhow::Result;

use crate::clip_files::ClipFile;
use crate::drafts::DraftStore;
use crate::shell;

/// A clip that got another place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Move {
    pub from: PathBuf,
    pub to: PathBuf,
}

/// Moves clips to a folder, and stops at the first problem. What was moved
/// before that stays there, so the caller can still take it back.
pub fn to_folder(
    files: &[ClipFile],
    folder: &Path,
    drafts: &DraftStore,
) -> (Vec<Move>, Result<()>) {
    let wanted = files
        .iter()
        .filter(|file| file.path.parent() != Some(folder))
        .map(|file| Move {
            from: file.path.clone(),
            to: file.moved_to(folder),
        });
    move_all(wanted, drafts)
}

/// Takes moves back.
pub fn back(moves: &[Move], drafts: &DraftStore) -> (Vec<Move>, Result<()>) {
    let wanted = moves.iter().rev().map(|done| Move {
        from: done.to.clone(),
        to: done.from.clone(),
    });
    move_all(wanted, drafts)
}

fn move_all(wanted: impl Iterator<Item = Move>, drafts: &DraftStore) -> (Vec<Move>, Result<()>) {
    let mut moves = Vec::new();
    for Move { from, to } in wanted {
        let to = match to_free_name(&from, &to) {
            Ok(to) => to,
            Err(error) => return (moves, Err(error)),
        };
        let kept = drafts.clip_moved(&from, &to);
        moves.push(Move { from, to });
        if let Err(error) = kept {
            return (moves, Err(error.into()));
        }
    }
    (moves, Ok(()))
}

/// Adds a number to the name if another clip already has it.
fn to_free_name(from: &Path, to: &Path) -> Result<PathBuf> {
    if let Some(folder) = to.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let mut target = to.to_owned();
    let mut number = 2;
    while !shell::move_file(from, &target)? {
        target = numbered(to, number);
        number += 1;
    }
    Ok(target)
}

/// Turns `Clip.mp4` and `Clip (2).mp4` into `Clip (3).mp4`.
fn numbered(path: &Path, number: u32) -> PathBuf {
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    let is_number = |text: &str| !text.is_empty() && text.chars().all(|c| c.is_ascii_digit());
    let plain = name
        .rsplit_once(" (")
        .filter(|(_, end)| end.strip_suffix(')').is_some_and(is_number))
        .map_or(&*name, |(start, _)| start);
    let extension = path.extension().unwrap_or_default().to_string_lossy();
    path.with_file_name(format!("{plain} ({number}).{extension}"))
}

#[cfg(test)]
mod tests {
    use std::time::SystemTime;

    use super::*;
    use crate::clip_files::ClipKind;

    fn file(path: PathBuf) -> ClipFile {
        ClipFile {
            path,
            kind: ClipKind::Unknown,
            game: String::new(),
            title: String::new(),
            modified: SystemTime::UNIX_EPOCH,
            size: 0,
        }
    }

    #[test]
    fn never_replaces_another_clip_and_can_be_undone() {
        let root = std::env::temp_dir().join(format!("shadowcut-moves-{}", std::process::id()));
        let (game, best) = (root.join("Game"), root.join("Best"));
        std::fs::create_dir_all(&game).unwrap();
        std::fs::create_dir_all(&best).unwrap();
        let drafts = DraftStore::at(root.join("drafts"));
        let write = |path: PathBuf| std::fs::write(&path, path.to_string_lossy().as_bytes());
        for path in [
            game.join("One.mp4"),
            game.join("Two (2).mp4"),
            best.join("One.mp4"),
            best.join("Two (2).mp4"),
        ] {
            write(path).unwrap();
        }
        let read = |path: PathBuf| std::fs::read_to_string(path).unwrap();
        let of = |path: PathBuf| path.to_string_lossy().into_owned();

        let files = [
            file(game.join("One.mp4")),
            file(game.join("Two (2).mp4")),
            file(best.join("One.mp4")),
            file(game.join("gone.mp4")),
        ];
        let (moves, result) = to_folder(&files, &best, &drafts);
        // The third one is already there, and the last one does not exist.
        assert!(result.is_err());
        let targets: Vec<_> = moves.iter().map(|done| done.to.clone()).collect();
        assert_eq!(
            targets,
            [best.join("One (2).mp4"), best.join("Two (3).mp4")]
        );
        assert_eq!(read(best.join("One.mp4")), of(best.join("One.mp4")));
        assert_eq!(read(best.join("One (2).mp4")), of(game.join("One.mp4")));
        assert!(!game.join("One.mp4").exists());

        // Also when the folder was deleted in the meantime.
        std::fs::remove_dir(&game).unwrap();
        let (moves, result) = back(&moves, &drafts);
        assert!(result.is_ok() && moves.len() == 2);
        assert_eq!(read(game.join("One.mp4")), of(game.join("One.mp4")));
        assert_eq!(read(game.join("Two (2).mp4")), of(game.join("Two (2).mp4")));
        std::fs::remove_dir_all(root).unwrap();
    }
}
