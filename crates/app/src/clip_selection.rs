//! The clips that the user marked to do something with all of them.

use std::cell::RefCell;
use std::collections::HashSet;
use std::path::PathBuf;

use slint::ComponentHandle;

use crate::app::{App, with_app};
use crate::clip_files::ClipFile;
use crate::clip_texts::counted;
use crate::clips_page::file_at;
use crate::editor;
use crate::ui::ClipsState;

/// Remembers the files themselves, because their places in the list change as
/// soon as a new clip is saved.
#[derive(Default)]
pub struct Selection(RefCell<HashSet<PathBuf>>);

impl Selection {
    pub fn contains(&self, file: &ClipFile) -> bool {
        self.0.borrow().contains(&file.path)
    }

    /// Lets go of what is no longer visible, so nothing happens to it unseen.
    pub fn keep_only(&self, shown: &[&ClipFile]) {
        self.0
            .borrow_mut()
            .retain(|path| shown.iter().any(|file| file.path == *path));
    }
}

pub fn connect(app: &App) {
    let state = app.ui.global::<ClipsState>();
    state.on_select(|id| with_app(|app| toggle(app, id)));
    state.on_select_all(|| with_app(select_all));
    state.on_select_none(|| with_app(select_none));
}

/// All marked files, in no particular order.
pub fn paths(app: &App) -> Vec<PathBuf> {
    app.clips.selection.0.borrow().iter().cloned().collect()
}

/// Marks these files instead of the others.
pub fn replace(app: &App, paths: Vec<PathBuf>) {
    let paths: HashSet<_> = paths.into_iter().collect();
    if *app.clips.selection.0.borrow() != paths {
        app.clips.selection.0.replace(paths);
        show(app);
    }
}

pub fn toggle(app: &App, id: i32) {
    let Some(file) = file_at(app, id) else {
        return;
    };
    let mut paths = app.clips.selection.0.borrow_mut();
    if !paths.remove(&file.path) {
        paths.insert(file.path);
    }
    drop(paths);
    show(app);
}

fn select_all(app: &App) {
    let shown = app.clips.grid().ids();
    let files = shown.into_iter().filter_map(|id| file_at(app, id));
    let paths = files.map(|file| file.path).collect();
    app.clips.selection.0.replace(paths);
    show(app);
}

pub fn select_none(app: &App) {
    if !app.clips.selection.0.take().is_empty() {
        show(app);
    }
}

/// All marked clips, in the order of the list.
pub fn files(app: &App) -> Vec<ClipFile> {
    app.clips
        .files()
        .iter()
        .filter(|file| app.clips.selection.contains(file))
        .cloned()
        .collect()
}

/// What an action on one clip is meant for: all marked ones if it is among
/// them. Otherwise it is about this one, and the others are let go.
pub fn files_with(app: &App, id: i32) -> Vec<ClipFile> {
    let Some(file) = file_at(app, id) else {
        return Vec::new();
    };
    if app.clips.selection.contains(&file) {
        return files(app);
    }
    select_none(app);
    vec![file]
}

/// Marks the cards and tells how many there are.
pub fn show(app: &App) {
    let selection = &app.clips.selection;
    let files = app.clips.files();
    app.clips
        .grid()
        .mark(|id| selection.contains(&files[id as usize]));
    editor::show_marks(app);
    let count = selection.0.borrow().len();
    let state = app.ui.global::<ClipsState>();
    state.set_selected_count(count as i32);
    state.set_selected_text(
        counted("clips.selected_one", "clips.selected", count, &app.texts()).into(),
    );
}
