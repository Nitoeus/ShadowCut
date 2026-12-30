//! The folders and clips next to the open one, and the way from one to another.

use std::cell::{Cell, RefCell};
use std::fs::OpenOptions;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use anyhow::Result;
use slint::{ComponentHandle, Model, ModelRc, VecModel};

use super::file_marks::{self, FileMarks};
use super::{close, has_open_clip, last_path, peek, put_down};
use crate::app::{App, in_window, with_app};
use crate::clip_files::{ClipFile, ClipKind};
use crate::clip_library::{Game, game_key};
use crate::clip_moves::Move;
use crate::clip_selection;
use crate::clip_texts::summary;
use crate::clips_page::wanted::{self, Visible};
use crate::clips_page::{self, run};
use crate::export_queue;
use crate::live_preview;
use crate::ui::{EditorState, FileRow, FilesState};
use crate::viewer;

/// The numbers of the two lists.
const UNCUT: i32 = 0;
const CUTS: i32 = 1;

/// The threads that read a clip need a moment to let go of it.
const LONGEST_WAIT: Duration = Duration::from_secs(3);
const RETRY: Duration = Duration::from_millis(40);

#[derive(Default)]
pub struct Files {
    rows: Rc<VecModel<FileRow>>,
    visible: Visible,
    /// The key of the folder whose clips are listed.
    open_folder: RefCell<Option<String>>,
    /// The clip that was open when the rows were made.
    shown_clip: RefCell<Option<PathBuf>>,
    /// Which clips to open once the list is up to date, the best one first.
    waiting: RefCell<Option<Vec<PathBuf>>>,
    /// The next clip is the one from before [`change_files`], which has its own
    /// message.
    pub is_return: Cell<bool>,
    pub(super) marks: FileMarks,
}

impl Files {
    pub(super) fn rows(&self) -> &VecModel<FileRow> {
        &self.rows
    }
}

pub fn connect(app: &App) {
    let state = app.ui.global::<FilesState>();
    state.set_rows(ModelRc::from(Rc::clone(&app.editor.files.rows)));
    state.on_scrolled(|first, rows| {
        with_app(|app| app.editor.files.visible.changed(first, rows, load_pictures));
    });
    state.on_toggle_folder(|key| with_app(|app| toggle_folder(app, &key)));
    state.on_choose_tab(|tab| {
        with_app(|app| {
            app.ui.global::<FilesState>().set_tab(tab);
            // Nothing happens to clips that are no longer visible.
            clip_selection::select_none(app);
            show(app);
        });
    });
    state.on_open_clip(|id| {
        with_app(|app| {
            if let Some(file) = clips_page::file_at(app, id) {
                clip_selection::select_none(app);
                open_clip(app, &file);
            }
        });
    });
    state.on_go(|forward| {
        with_app(|app| {
            let neighbor = {
                let (before, after) = neighbors(app);
                if forward {
                    after.into_iter().next()
                } else {
                    before.into_iter().next()
                }
            };
            if let Some(file) = neighbor {
                open_clip(app, &file);
            }
        });
    });
}

fn open_clip(app: &App, file: &ClipFile) {
    if last_path(app).as_deref() != Some(file.path.as_path()) || !has_open_clip(app) {
        clips_page::edit_file(app, file);
    }
}

fn toggle_folder(app: &App, key: &str) {
    let mut open = app.editor.files.open_folder.borrow_mut();
    *open = if open.as_deref() == Some(key) {
        None
    } else {
        Some(key.to_owned())
    };
    drop(open);
    // Nothing happens to clips that are no longer visible.
    clip_selection::select_none(app);
    show(app);
}

/// Lists the folders again. Called whenever the clips or the open one changed.
pub fn show(app: &App) {
    if !has_open_clip(app) {
        return;
    }
    let files = &app.editor.files;
    let current = last_path(app);
    let is_new = files.shown_clip.replace(current.clone()) != current;
    let state = app.ui.global::<FilesState>();
    let texts = app.texts();
    let clips = app.clips.files();
    let games = app.clips.games();
    let place = clips
        .iter()
        .position(|clip| Some(&clip.path) == current.as_ref());
    let current_key = place.map(|place| game_key(&clips[place].game));
    if is_new && let (Some(key), Some(place)) = (&current_key, place) {
        files.open_folder.replace(Some(key.clone()));
        state.set_tab(tab_of(&clips[place]));
    }
    let tab = state.get_tab();

    let open_folder = files.open_folder.borrow();
    let mut rows = Vec::new();
    let mut revealed = None;
    for game in games.iter() {
        let in_tab = in_tab(&clips, &game.clips, tab);
        // Clips can be moved to an empty folder, but it has no cuts.
        if in_tab.is_empty() && (tab == CUTS || !game.clips.is_empty()) {
            continue;
        }
        let is_open = open_folder.as_ref() == Some(&game.key);
        let size = in_tab.iter().map(|&index| clips[index].size).sum();
        rows.push(FileRow {
            is_open,
            is_current: current_key.as_ref() == Some(&game.key),
            count: in_tab.len() as i32,
            details: summary(in_tab.len(), size, &texts).into(),
            ..app.clips.folder_row(game, &texts)
        });
        if !is_open {
            continue;
        }
        for index in in_tab_sorted(app, game, tab) {
            let is_current = place == Some(index);
            if is_current {
                revealed = Some(rows.len());
            }
            rows.push(FileRow {
                is_current,
                ..app.clips.clip_row(index, &texts)
            });
        }
    }
    peek::hide(app);
    files.rows.set_vec(rows);
    file_marks::show(app);

    let siblings = place.map_or_else(Vec::new, |place| siblings(app, &games, &clips[place]));
    let index = siblings.iter().position(|&index| Some(index) == place);
    state.set_current(place.map_or(-1, |place| place as i32));
    state.set_has_previous(index.is_some_and(|index| index > 0));
    state.set_has_next(index.is_some_and(|index| index + 1 < siblings.len()));
    let position = index.map(|index| format!("{} / {}", index + 1, siblings.len()));
    state.set_position(position.unwrap_or_default().into());
    if is_new && let Some(revealed) = revealed {
        state.set_revealed(revealed as i32);
    }
    load_pictures(app);
}

/// Loads the pictures of the rows that are visible, or may soon be.
fn load_pictures(app: &App) {
    let files = &app.editor.files;
    let [seen, around] = files.visible.near(1, files.rows.row_count());
    let clips = |places: Vec<usize>| {
        let rows = places
            .into_iter()
            .filter_map(|row| files.rows.row_data(row));
        // Folders have a negative number.
        rows.filter_map(|row| usize::try_from(row.id).ok())
            .collect()
    };
    wanted::load_lists(app, clips(seen), clips(around));
}

/// Shows the picture and the length of a clip once they are known.
pub fn clip_loaded(app: &App, index: usize) {
    update_row(
        app,
        |row| !row.is_folder && row.id == index as i32,
        || app.clips.clip_row(index, &app.texts()),
    );
}

pub fn folder_loaded(app: &App, game: &Game) {
    update_row(
        app,
        |row| row.is_folder && row.key == game.key,
        || app.clips.folder_row(game, &app.texts()),
    );
}

fn update_row(app: &App, is_meant: impl Fn(&FileRow) -> bool, loaded: impl Fn() -> FileRow) {
    let rows = &app.editor.files.rows;
    let found = rows.iter().enumerate().find(|(_, row)| is_meant(row));
    if let Some((place, row)) = found {
        let new = FileRow {
            is_open: row.is_open,
            is_current: row.is_current,
            selected: row.selected,
            ..loaded()
        };
        // Only counts the clips of the open list.
        let new = if row.is_folder {
            FileRow {
                count: row.count,
                details: row.details,
                ..new
            }
        } else {
            new
        };
        rows.set_row_data(place, new);
    }
}

/// The list that a clip is in.
fn tab_of(file: &ClipFile) -> i32 {
    if file.kind == ClipKind::Edited {
        CUTS
    } else {
        UNCUT
    }
}

/// Those of the clips that belong to a list.
fn in_tab(files: &[ClipFile], clips: &[usize], tab: i32) -> Vec<usize> {
    let clips = clips.iter().copied();
    clips
        .filter(|&index| tab_of(&files[index]) == tab)
        .collect()
}

fn in_tab_sorted(app: &App, game: &Game, tab: i32) -> Vec<usize> {
    let sorted = app.clips.sorted(game, &app.texts());
    in_tab(&app.clips.files(), &sorted, tab)
}

/// The clips next to this one in the order of the list, and itself.
fn siblings(app: &App, games: &[Game], file: &ClipFile) -> Vec<usize> {
    let key = game_key(&file.game);
    let game = games.iter().find(|game| game.key == key);
    game.map_or_else(Vec::new, |game| in_tab_sorted(app, game, tab_of(file)))
}

/// The clips of the same folder before and after the open one, the nearest
/// ones first.
fn neighbors(app: &App) -> (Vec<ClipFile>, Vec<ClipFile>) {
    let clips = app.clips.files();
    let games = app.clips.games();
    let Some(current) = last_path(app) else {
        return Default::default();
    };
    let Some(place) = clips.iter().position(|clip| clip.path == current) else {
        return Default::default();
    };
    let siblings = siblings(app, &games, &clips[place]);
    let index = siblings.iter().position(|&index| index == place);
    let (before, after) = siblings.split_at(index.unwrap_or(0));
    let file = |&index: &usize| clips[index].clone();
    (
        before.iter().rev().map(file).collect(),
        after.iter().skip(1).map(file).collect(),
    )
}

/// Moves, renames or deletes clips on another thread. Windows refuses that for
/// files in use, so the editor and the viewer put their clips down in the
/// meantime. Afterwards they continue with them, or with the next ones if they
/// are gone.
pub fn change_files(
    app: &App,
    paths: Vec<PathBuf>,
    change: impl FnOnce() -> (Vec<Move>, Result<()>) + Send + 'static,
) {
    if export_queue::uses_any(app, &paths) {
        app.toasts.info(app, "export.in_use", "export.in_use_hint");
        return;
    }
    let is_used = uses_any(app, &paths);
    let mut wanted = Vec::new();
    if is_used {
        let (before, after) = neighbors(app);
        wanted.extend(last_path(app));
        wanted.extend(after.into_iter().chain(before).map(|file| file.path));
        put_down(app);
    }
    let watched = viewer::release(app, &paths);
    let is_previewed = live_preview::release(app, &paths);
    run(PathBuf::new(), move |_| {
        if is_used || is_previewed || watched.is_some() {
            wait_until_free(&paths);
        }
        let (moves, result) = change();
        if let Some(watched) = watched {
            let watched = follow(watched, &moves);
            in_window(move |app| {
                viewer::wait_for(app, watched);
                clips_page::refresh(app);
            });
        }
        if is_used {
            let wanted = follow(wanted, &moves);
            in_window(move |app| {
                app.editor.files.waiting.replace(Some(wanted));
                clips_page::refresh(app);
            });
        }
        result
    });
}

/// Opens what [`change_files`] left for later.
pub fn open_waiting(app: &App) {
    let Some(wanted) = app.editor.files.waiting.take() else {
        return;
    };
    // The user may have opened another clip in the meantime.
    if has_open_clip(app) || !app.ui.global::<EditorState>().get_has_clip() {
        return;
    }
    let found = {
        let clips = app.clips.files();
        wanted
            .iter()
            .find_map(|path| clips.iter().find(|clip| clip.path == *path))
            .cloned()
    };
    match found {
        Some(file) => {
            let is_return = wanted.first() == Some(&file.path);
            app.editor.files.is_return.set(is_return);
            clips_page::edit_file(app, &file);
        }
        None => close(app),
    }
}

fn uses_any(app: &App, paths: &[PathBuf]) -> bool {
    let session = app.editor.session.borrow();
    session.as_ref().is_some_and(|session| {
        session
            .footage()
            .paths()
            .any(|used| paths.iter().any(|path| path == used))
    })
}

/// Where the clips are after the moves.
fn follow(paths: Vec<PathBuf>, moves: &[Move]) -> Vec<PathBuf> {
    let moved = |path: PathBuf| {
        let to = moves.iter().find(|done| done.from == path);
        to.map_or(path, |done| done.to.clone())
    };
    paths.into_iter().map(moved).collect()
}

fn wait_until_free(paths: &[PathBuf]) {
    let start = Instant::now();
    // If this takes too long, the change itself reports the problem.
    while paths.iter().any(|path| is_in_use(path)) && start.elapsed() < LONGEST_WAIT {
        std::thread::sleep(RETRY);
    }
}

/// Whether another part of the program still reads the file.
fn is_in_use(path: &Path) -> bool {
    path.exists()
        && OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(path)
            .is_err()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_clips_to_their_new_place() {
        let paths = ["a", "b"].map(PathBuf::from).to_vec();
        let moves = [Move {
            from: "a".into(),
            to: "c".into(),
        }];
        assert_eq!(follow(paths, &moves), ["c", "b"].map(PathBuf::from));
    }

    #[test]
    fn cuts_have_a_list_of_their_own() {
        let file = |kind| ClipFile {
            path: "a.mp4".into(),
            kind,
            game: String::new(),
            title: String::new(),
            modified: std::time::SystemTime::UNIX_EPOCH,
            size: 1,
        };
        let files = [
            ClipKind::Replay,
            ClipKind::Edited,
            ClipKind::Unknown,
            ClipKind::Recording,
        ]
        .map(file);
        assert_eq!(in_tab(&files, &[3, 2, 1, 0], UNCUT), [3, 2, 0]);
        assert_eq!(in_tab(&files, &[3, 2, 1, 0], CUTS), [1]);
    }

    #[test]
    fn notices_files_in_use() {
        let path = std::env::temp_dir().join(format!("shadowcut-used-{}", std::process::id()));
        std::fs::write(&path, "video").unwrap();
        let reader = std::fs::File::open(&path).unwrap();
        assert!(is_in_use(&path));
        drop(reader);
        assert!(!is_in_use(&path));
        std::fs::remove_file(path).unwrap();
    }
}
