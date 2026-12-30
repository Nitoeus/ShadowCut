//! Brings more files into the open clip: clips that continue it, and music.

use std::path::{Path, PathBuf};

use slint::ComponentHandle;

use super::has_open_clip;
use super::in_session;
use super::session::Session;
use super::with_session;
use crate::app::{App, with_app};
use crate::clip_files::is_video;
use crate::clips_page;
use crate::shell;
use crate::ui::{AddClipState, EditorState};

/// The files that are offered as music.
const MUSIC: [&str; 7] = ["mp3", "wav", "m4a", "flac", "ogg", "opus", "wma"];

pub fn connect(app: &App) {
    let state = app.ui.global::<AddClipState>();
    state.on_open(|| {
        with_session(|app, session| {
            session.stop(app);
            let state = app.ui.global::<AddClipState>();
            state.set_search("".into());
            state.set_game(session.game().into());
            state.set_visible(true);
            clips_page::show_addable(app);
        });
    });
    state.on_changed(|| with_app(clips_page::show_addable));
    state.on_add(|id| {
        with_session(|app, session| {
            reset(app);
            if let Some(path) = clips_page::path_of(app, id) {
                add(session, vec![path]);
            }
        });
    });
    state.on_add_chosen(|| with_app(add_chosen));
    let editor = app.ui.global::<EditorState>();
    editor.on_add_music(|| with_session(choose_music));
}

/// Continues the open clip with the chosen ones. Without one, the first of them
/// is opened.
pub fn add_chosen(app: &App) {
    let chosen = app.clips.chosen.borrow().clone();
    let mut paths: Vec<_> = chosen.iter().map(|file| file.path.clone()).collect();
    if has_open_clip(app) {
        with_session(|_, session| add(session, paths));
    } else if let Some(first) = chosen.first() {
        clips_page::edit_file(app, first);
        let others = paths.split_off(1);
        app.editor
            .following
            .replace(Some((first.path.clone(), others)));
    }
}

/// Adds what was chosen together with the clip that was just opened.
pub(super) fn add_following(app: &App, session: &Session, opened: &Path) {
    if let Some((first, others)) = app.editor.following.take()
        && first == opened
        && !others.is_empty()
    {
        add(session, others);
    }
}

/// Hides the list.
pub fn reset(app: &App) {
    app.ui.global::<AddClipState>().set_visible(false);
}

fn choose_music(app: &App, session: &mut Session) {
    session.stop(app);
    let (id, name) = (session.id(), app.texts().get("editor.music_files"));
    std::thread::spawn(move || {
        let chosen = shell::pick_file(&name, &MUSIC);
        in_session(id, |app, session| match chosen {
            Ok(Some(path)) => add(session, vec![path]),
            Ok(None) => {}
            Err(error) => app
                .toasts
                .problem(app, "editor.add_failed", &error.to_string()),
        });
    });
}

/// Uses files that were dropped onto the window. Others are left out.
pub(super) fn add_dropped(app: &App, session: &Session, mut files: Vec<PathBuf>) {
    files.retain(|file| is_video(file) || is_music(file));
    if files.is_empty() {
        app.toasts
            .info(app, "editor.drop_unknown", "editor.drop_unknown_hint");
    } else {
        add(session, files);
    }
}

fn is_music(file: &Path) -> bool {
    let extension = file.extension().unwrap_or_default();
    MUSIC
        .iter()
        .any(|known| extension.eq_ignore_ascii_case(known))
}

fn add(session: &Session, files: Vec<PathBuf>) {
    let before = session.footage().clone();
    let id = session.id();
    std::thread::spawn(move || {
        let mut footage = before.clone();
        let mut added = Vec::new();
        let mut problem = None;
        for file in &files {
            match footage.add(file) {
                Ok(number) => added.push(number),
                Err(error) => {
                    let name = file.file_name().unwrap_or_default().to_string_lossy();
                    problem = Some(format!("{name}: {error}"));
                }
            }
        }
        in_session(id, move |app, session| {
            if !added.is_empty() {
                if *session.footage() != before {
                    // Others were added meanwhile. These files come after them,
                    // because replacing the footage would lose the others.
                    add(session, files);
                    return;
                }
                session.extend(app, footage, &added);
            }
            if let Some(problem) = problem {
                app.toasts.problem(app, "editor.add_failed", &problem);
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_music_by_its_extension() {
        assert!(is_music(Path::new("Song.MP3")) && is_music(Path::new("a.b.flac")));
        assert!(!is_music(Path::new("Clip.mp4")) && !is_music(Path::new("mp3")));
    }
}
