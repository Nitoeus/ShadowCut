//! Puts clips into the recycle bin, and takes them out again.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use anyhow::{Result, anyhow};
use slint::ComponentHandle;

use crate::app::{App, in_window};
use crate::clip_moves::{self, Move};
use crate::clip_texts::counted;
use crate::clips_page;
use crate::drafts::DraftStore;
use crate::shell;
use crate::ui::ClipMenuState;

/// Nobody remembers what was deleted before that.
const MOST: usize = 20;

/// What was deleted since the window was opened. Clips that were deleted
/// together also come back together.
#[derive(Default)]
pub struct Deletions(RefCell<Vec<Vec<Move>>>);

/// Deletes several clips. One that cannot go does not hold up the others.
/// Returns where they are in the bin, and the first problem.
pub fn recycle_all(paths: &[PathBuf]) -> (Vec<Move>, Result<()>) {
    let (mut moves, mut first) = (Vec::new(), Ok(()));
    for (from, result) in paths.iter().zip(shell::recycle_all(paths)) {
        match result {
            Ok(Some(to)) => moves.push(Move {
                from: from.clone(),
                to,
            }),
            // Windows asked, and the user let it go for good or kept it.
            Ok(None) => {}
            Err(error) => first = first.and(Err(error)),
        }
    }
    (moves, first)
}

/// Offers to take a deletion back.
pub fn deleted(app: &App, moves: Vec<Move>) {
    if moves.is_empty() {
        return;
    }
    let texts = app.texts();
    let title = counted("clips.deleted_one", "clips.deleted", moves.len(), &texts);
    let mut deletions = app.deletions.0.borrow_mut();
    deletions.push(moves);
    if deletions.len() > MOST {
        deletions.remove(0);
    }
    drop(deletions);
    show(app, true);
    app.toasts
        .deleted(app, &title, &texts.get("clips.deleted_hint"));
}

/// Ctrl + Z is about the edit again.
pub fn edited(app: &App) {
    app.ui.global::<ClipMenuState>().set_deleted_last(false);
}

fn show(app: &App, is_last: bool) {
    let can_undo = !app.deletions.0.borrow().is_empty();
    let state = app.ui.global::<ClipMenuState>();
    state.set_can_undo_delete(can_undo);
    state.set_deleted_last(can_undo && is_last);
}

/// Brings back what was deleted last.
pub fn undo(app: &App) {
    let Some(moves) = app.deletions.0.borrow_mut().pop() else {
        return;
    };
    let is_last = app.ui.global::<ClipMenuState>().get_deleted_last();
    show(app, is_last);
    app.toasts.hide(app);
    let gone = app.texts().get("clips.not_in_bin");
    clips_page::run(PathBuf::new(), move |_| {
        let (count, result) = restore(&moves, &DraftStore::for_user(), &gone);
        in_window(move |app| {
            if count > 0 {
                let texts = app.texts();
                let title = counted("clips.restored_one", "clips.restored", count, &texts);
                app.toasts.moved(app, &title, "", Vec::new());
            }
            clips_page::refresh(app);
        });
        result
    });
}

/// Returns how many clips are back, and the first problem.
fn restore(moves: &[Move], drafts: &DraftStore, gone: &str) -> (usize, Result<()>) {
    let (mut count, mut first) = (0, Ok(()));
    for deleted in moves {
        if !deleted.to.exists() {
            let name = deleted.from.file_name().unwrap_or_default();
            let problem = anyhow!("{}: {gone}", name.to_string_lossy());
            first = first.and(Err(problem));
            continue;
        }
        let (back, result) = clip_moves::back(std::slice::from_ref(deleted), drafts);
        count += back.len();
        first = first.and(result);
        if !back.is_empty() {
            forget(&deleted.to);
        }
    }
    (count, first)
}

/// Removes the note about a file that is no longer in the bin. Windows calls
/// the file itself `$R…` and its note `$I…`.
fn forget(file: &Path) {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    if let Some(rest) = name.strip_prefix("$R") {
        // Without the file, Windows also ignores the note.
        let _ = std::fs::remove_file(file.with_file_name(format!("$I{rest}")));
    }
}

#[cfg(test)]
mod tests {
    use shadowcut_platform::ComGuard;

    use super::*;

    #[test]
    fn deleted_clips_come_back() {
        let _com = ComGuard::for_shell();
        let root = std::env::temp_dir().join(format!("shadowcut-bin-{}", std::process::id()));
        let game = root.join("Portal");
        std::fs::create_dir_all(&game).unwrap();
        let drafts = DraftStore::at(root.join("drafts"));
        let clips = ["One.mp4", "Two.mp4"].map(|name| game.join(name));
        for clip in &clips {
            std::fs::write(clip, clip.to_string_lossy().as_bytes()).unwrap();
        }
        let (moves, result) = recycle_all(&clips);
        result.unwrap();
        assert_eq!(moves.len(), 2);
        assert!(clips.iter().all(|clip| !clip.exists()));
        // Its folder went, too.
        std::fs::remove_dir(&game).unwrap();

        let (count, result) = restore(&moves, &drafts, "gone");
        result.unwrap();
        assert_eq!(count, 2);
        for clip in &clips {
            let text = std::fs::read_to_string(clip).unwrap();
            assert_eq!(text, clip.to_string_lossy());
        }
        // A second time, there is nothing left in the bin.
        let (count, result) = restore(&moves, &drafts, "gone");
        assert!(count == 0 && result.is_err());
        std::fs::remove_dir_all(root).unwrap();
    }
}
