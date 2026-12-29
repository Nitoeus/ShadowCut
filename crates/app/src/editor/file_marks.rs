//! Marks several clips of the open folder, to do something with all of them.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;

use slint::{ComponentHandle, Model};

use crate::app::{App, with_app};
use crate::clip_selection;
use crate::clips_page;
use crate::ui::{FileRow, FilesState};

#[derive(Default)]
pub struct FileMarks {
    /// Where the next range starts.
    anchor: RefCell<Option<PathBuf>>,
    /// Marked before the mouse began to sweep over others.
    kept: RefCell<Vec<PathBuf>>,
    /// The same, also if the sweep replaces them.
    before: RefCell<Vec<PathBuf>>,
    is_sweeping: Cell<bool>,
}

pub fn connect(app: &App) {
    let state = app.ui.global::<FilesState>();
    state.on_sweep(|from, to, adds| with_app(|app| sweep(app, from, to, adds)));
    state.on_sweep_done(|| with_app(|app| app.editor.files.marks.is_sweeping.set(false)));
    state.on_sweep_cancel(|| with_app(cancel));
    state.on_mark(|id| with_app(|app| mark(app, id)));
    state.on_mark_to(|id| with_app(|app| mark_to(app, id)));
}

/// Marks everything between two rows. `adds` keeps what was marked before.
fn sweep(app: &App, from: i32, to: i32, adds: bool) {
    let marks = &app.editor.files.marks;
    if !marks.is_sweeping.replace(true) {
        let before = clip_selection::paths(app);
        let kept = if adds { before.clone() } else { Vec::new() };
        marks.before.replace(before);
        marks.kept.replace(kept);
        let start = usize::try_from(from).ok();
        let row = start.and_then(|row| app.editor.files.rows().row_data(row));
        marks.anchor.replace(row.and_then(|row| path_of(app, &row)));
    }
    let mut paths = marks.kept.borrow().clone();
    paths.extend(between(app, from, to));
    clip_selection::replace(app, paths);
}

fn cancel(app: &App) {
    let marks = &app.editor.files.marks;
    if marks.is_sweeping.replace(false) {
        clip_selection::replace(app, marks.before.take());
    }
}

fn mark(app: &App, id: i32) {
    let path = clips_page::path_of(app, id);
    app.editor.files.marks.anchor.replace(path);
    clip_selection::toggle(app, id);
}

/// Marks everything from the last marked clip, or the open one, to this one.
fn mark_to(app: &App, id: i32) {
    let anchor = app.editor.files.marks.anchor.borrow().clone();
    let anchor = anchor.or_else(|| super::last_path(app));
    let rows = app.editor.files.rows();
    let row_of = |wanted: &PathBuf| {
        rows.iter()
            .position(|row| path_of(app, &row).as_ref() == Some(wanted))
    };
    let to = clips_page::path_of(app, id).and_then(|path| row_of(&path));
    let Some(to) = to else {
        return;
    };
    let from = anchor.as_ref().and_then(row_of).unwrap_or(to);
    clip_selection::replace(app, between(app, from as i32, to as i32));
}

/// The clips of these rows and all between them.
fn between(app: &App, from: i32, to: i32) -> Vec<PathBuf> {
    let (first, last) = (from.min(to).max(0), from.max(to));
    let rows = app.editor.files.rows();
    (first..=last)
        .filter_map(|row| rows.row_data(row as usize))
        .filter_map(|row| path_of(app, &row))
        .collect()
}

fn path_of(app: &App, row: &FileRow) -> Option<PathBuf> {
    if row.is_folder {
        return None;
    }
    clips_page::path_of(app, row.id)
}

/// Shows which rows are marked.
pub fn show(app: &App) {
    let rows = app.editor.files.rows();
    let marked = clip_selection::paths(app);
    for (index, row) in rows.iter().enumerate() {
        let selected = path_of(app, &row).is_some_and(|path| marked.contains(&path));
        if selected != row.selected {
            rows.set_row_data(index, FileRow { selected, ..row });
        }
    }
}
