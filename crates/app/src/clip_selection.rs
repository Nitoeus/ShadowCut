//! The clips that the user marked to do something with all of them.

use std::cell::RefCell;
use std::collections::HashSet;
use std::path::PathBuf;

use slint::ComponentHandle;

use crate::app::{App, with_app};
use crate::clip_files::ClipFile;
use crate::clip_texts::counted;
use crate::clips_page::{file_at, place_of};
use crate::editor;
use crate::folder_selection;
use crate::ui::ClipsState;

/// Remembers the files themselves, because their places in the list change as
/// soon as a new clip is saved.
#[derive(Default)]
pub struct Selection {
    paths: RefCell<HashSet<PathBuf>>,
    /// Where the next range starts.
    anchor: RefCell<Option<PathBuf>>,
    /// Marked before the mouse began to sweep over others.
    kept: RefCell<HashSet<PathBuf>>,
}

impl Selection {
    pub fn contains(&self, file: &ClipFile) -> bool {
        self.paths.borrow().contains(&file.path)
    }

    /// Lets go of what is no longer visible, so nothing happens to it unseen.
    pub fn keep_only(&self, shown: &[&ClipFile]) {
        let mut paths = self.paths.borrow_mut();
        if !paths.is_empty() {
            let shown: HashSet<_> = shown.iter().map(|file| &file.path).collect();
            paths.retain(|path| shown.contains(path));
        }
    }
}

pub fn connect(app: &App) {
    let state = app.ui.global::<ClipsState>();
    state.on_select(|id| with_app(|app| toggle(app, id)));
    state.on_select_to(|id| with_app(|app| select_to(app, id)));
    state.on_begin_sweep(|adds| with_app(|app| begin_sweep(app, adds)));
    state.on_sweep(|id, is_in| with_app(|app| sweep(app, id, is_in)));
    state.on_select_all(|| with_app(select_all));
    state.on_select_none(|| with_app(select_none));
}

/// All marked files, in no particular order.
pub fn paths(app: &App) -> Vec<PathBuf> {
    app.clips.selection.paths.borrow().iter().cloned().collect()
}

/// Marks these files instead of the others.
pub fn replace(app: &App, paths: Vec<PathBuf>) {
    let paths: HashSet<_> = paths.into_iter().collect();
    if *app.clips.selection.paths.borrow() != paths {
        app.clips.selection.paths.replace(paths);
        show(app);
    }
}

pub fn toggle(app: &App, id: i32) {
    let Some(file) = file_at(app, id) else {
        return;
    };
    let selection = &app.clips.selection;
    selection.anchor.replace(Some(file.path.clone()));
    let mut paths = selection.paths.borrow_mut();
    if !paths.remove(&file.path) {
        paths.insert(file.path);
    }
    drop(paths);
    folder_selection::select_none(app);
    show(app);
}

fn begin_sweep(app: &App, adds: bool) {
    if !adds {
        select_none(app);
    }
    let selection = &app.clips.selection;
    selection.kept.replace(selection.paths.borrow().clone());
}

/// Marks a clip while the mouse has it in its area. Those from before stay.
fn sweep(app: &App, id: i32, is_in: bool) {
    let Some(file) = file_at(app, id) else {
        return;
    };
    let selection = &app.clips.selection;
    let has_changed = if is_in {
        selection.anchor.replace(Some(file.path.clone()));
        selection.paths.borrow_mut().insert(file.path)
    } else {
        !selection.kept.borrow().contains(&file.path)
            && selection.paths.borrow_mut().remove(&file.path)
    };
    if has_changed {
        folder_selection::select_none(app);
        show(app);
    }
}

/// Marks everything on the page from the last marked clip to this one.
fn select_to(app: &App, id: i32) {
    let selection = &app.clips.selection;
    let anchor = selection.anchor.borrow().clone();
    let shown = app.clips.grid().ids();
    let place_of = |path: PathBuf| {
        let file = place_of(app, &path)? as i32;
        shown.iter().position(|&id| id == file)
    };
    let from = anchor.and_then(place_of);
    let to = shown.iter().position(|&shown| shown == id);
    let (Some(from), Some(to)) = (from, to) else {
        toggle(app, id);
        return;
    };
    let range = &shown[from.min(to)..=from.max(to)];
    let files = range.iter().filter_map(|&id| file_at(app, id));
    let paths: Vec<_> = files.map(|file| file.path).collect();
    selection.paths.borrow_mut().extend(paths);
    folder_selection::select_none(app);
    show(app);
}

fn select_all(app: &App) {
    let shown = app.clips.grid().ids();
    let files = shown.into_iter().filter_map(|id| file_at(app, id));
    let paths = files.map(|file| file.path).collect();
    app.clips.selection.paths.replace(paths);
    folder_selection::select_none(app);
    show(app);
}

pub fn select_none(app: &App) {
    app.clips.selection.anchor.replace(None);
    if !app.clips.selection.paths.take().is_empty() {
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
    let count = selection.paths.borrow().len();
    let state = app.ui.global::<ClipsState>();
    state.set_selected_count(count as i32);
    state.set_selected_text(
        counted("clips.selected_one", "clips.selected", count, &app.texts()).into(),
    );
}
