mod addable;
mod kinds;
mod views;
pub mod wanted;

use std::cell::{Cell, Ref, RefCell};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use shadowcut_i18n::Texts;
use shadowcut_platform::{ComGuard, free_space, steam_games};
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, VecModel};

use crate::accent;
use crate::app::{App, in_window, with_app};
use crate::app_icons;
use crate::clip_drag::{self, Dragging};
use crate::clip_files::{self, ClipFile, Found};
use crate::clip_grid::ClipGrid;
use crate::clip_library::{self, Filter, Game, SortOrder};
use crate::clip_moves::Move;
use crate::clip_pictures::ClipPictures;
use crate::clip_selection::{self, Selection};
use crate::clip_texts::{
    self, clip_title, counted, day_name, details_of_day, game_name, game_title, summary,
};
use crate::covers;
use crate::drafts::DraftStore;
use crate::editor;
use crate::favourites::Favourites;
use crate::folder_selection::{self, FolderSelection};
use crate::live_preview;
use crate::online_covers::{self, Asked};
use crate::pinned_folders;
use crate::settings_page;
use crate::shell::{self, Day};
use crate::ui::{AddClipState, AppState, Clip, ClipsState, GameView, Page};
use crate::viewer;
use addable::Addable;
pub use addable::show as show_addable;
use wanted::Visible;

/// How many clips the record page shows below the newest one.
const RECENT_CLIPS: usize = 4;

/// The clips that are listed in the window.
#[derive(Default)]
pub struct ClipsPage {
    files: RefCell<Vec<ClipFile>>,
    games: RefCell<Vec<Game>>,
    /// The clips from which others were cut.
    originals: RefCell<HashSet<PathBuf>>,
    pub order: Cell<SortOrder>,
    pictures: ClipPictures,
    grid: ClipGrid,
    visible: Visible,
    latest_views: Rc<VecModel<Clip>>,
    recent_views: Rc<VecModel<Clip>>,
    game_views: Rc<VecModel<GameView>>,
    addable: Addable,
    /// The keys of clips with a draft.
    drafts: RefCell<HashSet<String>>,
    pub favourites: Favourites,
    /// The clips whose menu was opened last, or that the mouse carries.
    pub chosen: RefCell<Vec<ClipFile>>,
    pub selection: Selection,
    pub folder_selection: FolderSelection,
    pub dragging: Dragging,
    pub asked: Asked,
    /// The key of a folder that was just created.
    pub new_folder: RefCell<Option<String>>,
    /// The places of the clips on the page, in its order.
    listed: RefCell<Vec<usize>>,
    /// What is left on the drive of the clips, if that is known.
    pub free_space: Cell<Option<u64>>,
    /// Counts the searches, so results of an older one are dropped.
    search: Arc<AtomicU64>,
}

pub fn connect(app: &App) {
    let state = app.ui.global::<ClipsState>();
    state.set_lines(app.clips.grid.lines());
    state.set_latest(ModelRc::from(Rc::clone(&app.clips.latest_views)));
    state.set_recent(ModelRc::from(Rc::clone(&app.clips.recent_views)));
    state.set_games(ModelRc::from(Rc::clone(&app.clips.game_views)));
    addable::connect(app);
    state.on_changed(|| with_app(show));
    state.on_fit(|columns| with_app(|app| app.clips.grid.fit(columns as usize)));
    state.on_scrolled(|first, lines| {
        with_app(|app| app.clips.visible.changed(first, lines, wanted::load));
    });
    state.on_open_game(|key| with_app(|app| open(app, &key, false)));
    state.on_open_favourites(|| with_app(|app| open(app, "", true)));
    state.on_choose_cover(|key| choose_cover(key.into()));
    state.on_refresh(|| with_app(refresh));
    state.on_edit(|id| with_app(|app| edit(app, id)));
    state.on_play(|id| with_app(|app| play(app, id)));
    state.on_toggle_favourite(|id| {
        with_app(|app| {
            if let Some(path) = path_of(app, id) {
                toggle_favourites(app, &[path]);
            }
        });
    });
}

/// Lists the clips again. The pictures follow one by one.
pub fn refresh(app: &App) {
    let folder = app.settings.borrow().output_folder.clone();
    let latest = Arc::clone(&app.clips.search);
    let search = latest.fetch_add(1, Ordering::Relaxed) + 1;
    let state = app.ui.global::<ClipsState>();
    if !state.get_unreadable().is_empty() {
        // Trying again may take a while, such as with a network drive.
        state.set_unreadable("".into());
        state.set_is_loading(true);
    }
    std::thread::spawn(move || {
        let is_latest = || latest.load(Ordering::Relaxed) == search;
        let (found, unreadable) = match clip_files::find(&folder, is_latest) {
            Ok(Some(found)) => (found, String::new()),
            Ok(None) => return,
            Err(error) => (Found::default(), format!("{}\n{error}", folder.display())),
        };
        let mut games = clip_library::games(&found, &steam_games(), &pinned_folders::load());
        app_icons::find(&mut games);
        let drafts = DraftStore::for_user().keys();
        let free = free_space(&folder);
        in_window(move |app| {
            app.clips.free_space.set(free);
            settings_page::show_room(app);
            if app.clips.search.load(Ordering::Relaxed) != search || clip_drag::holds_list(app) {
                return;
            }
            let state = app.ui.global::<ClipsState>();
            state.set_is_loading(false);
            state.set_unreadable(unreadable.into());
            let Found {
                clips, originals, ..
            } = found;
            app.clips.originals.replace(originals);
            app.clips.pictures.keep_only(&clips);
            app.clips.files.replace(clips);
            app.clips.games.replace(games);
            app.clips.drafts.replace(drafts);
            show(app);
            look_for_covers(app);
            editor::open_waiting(app);
            viewer::open_waiting(app);
            if app.ui.global::<AddClipState>().get_visible() {
                addable::show(app);
            }
        });
    });
}

/// Downloads pictures of games that have none.
pub fn look_for_covers(app: &App) {
    online_covers::look_up(app, &app.clips.games.borrow());
}

/// Shows what the user wants to see of the known clips.
pub fn show(app: &App) {
    let state = app.ui.global::<ClipsState>();
    let page = &app.clips;
    let (files, games) = (page.files.borrow(), page.games.borrow());
    let texts = app.texts();
    // The open folder may just have been deleted.
    let open = games.iter().find(|game| state.get_game() == game.key);
    if open.is_none() {
        state.set_game("".into());
    }

    let only_favourites = state.get_only_favourites();
    let title = match open {
        Some(game) => game_title(&game.title, &texts),
        None if only_favourites => texts.get("clips.favourites"),
        None => texts.get("clips.all"),
    };
    state.set_title(title.into());

    let filter = Filter {
        game: open.map(|game| game.key.clone()),
        search: state.get_search().to_string(),
    };
    let mut clips = clip_library::select(&files, &filter, |file| {
        clip_texts::searched(file, &games, &texts)
    });
    if only_favourites {
        clips.retain(|&index| page.favourites.contains(&files[index].path));
    }
    let counts = VecModel::from(kinds::count(&files, &clips));
    state.set_kind_counts(ModelRc::from(Rc::new(counts)));
    kinds::keep(&files, &mut clips, state.get_kind());
    page.sort(&mut clips, &texts);
    // The editor lists its folders without the filters of this page.
    let shown: Vec<&ClipFile> = if app.ui.global::<AppState>().get_page() == Page::Editor {
        files.iter().collect()
    } else {
        clips.iter().map(|&index| &files[index]).collect()
    };
    page.selection.keep_only(&shown);
    page.folder_selection.keep_only(&games);
    page.listed.replace(clips.clone());

    state.set_has_clips(!files.is_empty());
    state.set_is_folder_empty(open.is_some_and(|game| game.clips.is_empty()));
    // Without the list, nobody knows how many there are.
    let is_known = !state.get_is_loading() && state.get_unreadable().is_empty();
    let size = is_known.then(|| files.iter().map(|file| file.size).sum());
    let summary_of_all = size.map(|size| summary(files.len(), size, &texts));
    state.set_summary(summary_of_all.unwrap_or_default().into());
    show_space(app, size, &texts);
    show_favourite_count(app);
    show_originals(app, &texts);

    // Otherwise the days would be mixed.
    let has_days = page.order.get().is_by_time();
    let mut last_day: Option<Day> = None;
    let views = clips.iter().map(|&index| {
        let file = &files[index];
        let heading = shell::day(file.modified)
            .filter(|day| has_days && last_day.replace(*day) != Some(*day))
            .map(|day| day_name(day, file, &texts))
            .unwrap_or_default();
        let view = page.view(index, file, &texts);
        Clip {
            title: clip_title(file, &games, &texts).into(),
            details: if has_days {
                details_of_day(file, &texts).into()
            } else {
                view.details.clone()
            },
            heading: heading.into(),
            selected: page.selection.contains(file),
            ..view
        }
    });
    page.grid.show(views.collect());
    let recent = files.iter().take(1 + RECENT_CLIPS).enumerate();
    let views = recent.map(|(index, file)| {
        let view = page.view(index, file, &texts);
        Clip {
            title: clip_title(file, &games, &texts).into(),
            // The small cards after the newest clip have no room for the size.
            details: if index == 0 {
                view.details.clone()
            } else {
                clip_texts::origin(file, &texts).into()
            },
            ..view
        }
    });
    let mut views: Vec<Clip> = views.collect();
    page.recent_views
        .set_vec(views.split_off(views.len().min(1)));
    page.latest_views.set_vec(views);
    show_large_picture(app);
    let views = games
        .iter()
        .map(|game| page.game_view(game, &files, &texts));
    page.game_views.set_vec(views.collect::<Vec<_>>());
    if let Some(key) = page.new_folder.take()
        && let Some(place) = games.iter().position(|game| game.key == key)
    {
        // The row starts with all clips.
        state.set_revealed(place as i32 + 1);
    }

    drop((files, games));
    wanted::load(app);
    clip_selection::show(app);
    folder_selection::show(app);
    // Whatever had the keys was replaced with the lists.
    state.set_listed(state.get_listed() + 1);
    editor::show_files(app);
    viewer::show_place(app);
    live_preview::follow_list(app);
    accent::show(app);
}

/// The clips of the open folder that can go, because they were already cut.
/// Those that still matter to the user stay.
pub fn originals(app: &App) -> Vec<ClipFile> {
    let page = &app.clips;
    let open = app.ui.global::<ClipsState>().get_game();
    let originals = page.originals.borrow();
    let can_go = |file: &&ClipFile| {
        originals.contains(&file.path)
            && (open.is_empty() || open == clip_library::game_key(&file.game))
            && !page.favourites.contains(&file.path)
            && !page.has_draft(file)
    };
    page.files().iter().filter(can_go).cloned().collect()
}

fn show_originals(app: &App, texts: &Texts) {
    let originals = originals(app);
    let size = originals.iter().map(|file| file.size).sum();
    let count = originals.len();
    let count_text = counted("clips.originals_one", "clips.originals", count, texts);
    let state = app.ui.global::<ClipsState>();
    state.set_originals_count(count as i32);
    state.set_originals_text(format!("{count_text} · {}", texts.size(size)).into());
}

/// How much of the drive the clips need, as far as that is known.
fn show_space(app: &App, used: Option<u64>, texts: &Texts) {
    let free = app.clips.free_space.get();
    let state = app.ui.global::<ClipsState>();
    let text = |key, size: Option<u64>| {
        let text = size.map(|size| texts.with(key, "size", &texts.size(size)));
        SharedString::from(text.unwrap_or_default())
    };
    state.set_used_space(text("clips.used_space", used));
    state.set_free_space(text("clips.free_space", free));
    let share = used
        .zip(free)
        .map(|(used, free)| used as f32 / (used + free).max(1) as f32);
    state.set_used_share(share.unwrap_or_default());
}

fn show_favourite_count(app: &App) {
    let files = app.clips.files();
    let favourites = files.iter().map(|file| &file.path);
    let count = favourites.filter(|path| app.clips.favourites.contains(path));
    let count = match count.count() {
        0 => app.texts().get("clips.no_clips"),
        count => counted("clips.count_one", "clips.count", count, &app.texts()),
    };
    let state = app.ui.global::<ClipsState>();
    state.set_favourites_summary(count.into());
}

/// The newest clip has a large picture on the record page.
pub fn show_large_picture(app: &App) {
    let files = app.clips.files();
    let newest = files.first();
    let picture = newest.and_then(|file| app.clips.pictures.large(file));
    let state = app.ui.global::<ClipsState>();
    state.set_hero_picture(picture.unwrap_or_default());
}

/// The file of a clip in one of the lists.
pub fn path_of(app: &App, id: i32) -> Option<PathBuf> {
    file_at(app, id).map(|file| file.path)
}

pub fn file_at(app: &App, id: i32) -> Option<ClipFile> {
    let files = app.clips.files.borrow();
    files.get(usize::try_from(id).ok()?).cloned()
}

/// Where a file is in the list of all clips.
pub fn place_of(app: &App, path: &Path) -> Option<usize> {
    app.clips.files().iter().position(|file| file.path == path)
}

pub fn file_of(app: &App, path: &Path) -> Option<ClipFile> {
    let place = place_of(app, path)?;
    app.clips.files().get(place).cloned()
}

/// The clips on the page in their order. All clips if `path` is not one of
/// them, because then it was found elsewhere.
pub fn listed_with(app: &App, path: Option<&Path>) -> Vec<PathBuf> {
    let files = app.clips.files();
    let listed = app.clips.listed.borrow();
    let paths = |place: &usize| files.get(*place).map(|file| file.path.clone());
    let listed: Vec<_> = listed.iter().filter_map(paths).collect();
    if listed.iter().any(|clip| Some(clip.as_path()) == path) {
        listed
    } else {
        files.iter().map(|file| file.path.clone()).collect()
    }
}

/// Gives clips a star, or takes it away if all have one.
pub fn toggle_favourites(app: &App, paths: &[PathBuf]) {
    if let Err(error) = app.clips.favourites.toggle(paths) {
        report(&error);
        return;
    }
    if app.ui.global::<ClipsState>().get_only_favourites() {
        show(app);
        return;
    }
    show_favourite_count(app);
    for path in paths {
        if let Some(place) = place_of(app, path) {
            let is_favourite = app.clips.favourites.contains(path);
            app.clips
                .update(place, |clip| clip.favourite = is_favourite);
        }
    }
    viewer::show_place(app);
}

/// Keeps the stars of clips that were moved.
pub fn follow_favourites(app: &App, moves: &[Move]) {
    if let Err(error) = app.clips.favourites.follow(moves) {
        report(&error);
    }
}

pub fn has_draft(app: &App, file: &ClipFile) -> bool {
    app.clips.has_draft(file)
}

/// What the user calls a clip, or else its game.
pub fn title_of(app: &App, file: &ClipFile) -> String {
    clip_title(file, &app.clips.games.borrow(), &app.texts())
}

/// The same for a file that may not be in the list.
pub fn title_of_path(app: &App, path: &Path) -> String {
    let file = app
        .clips
        .files()
        .iter()
        .find(|file| file.path == path)
        .cloned();
    file.map_or_else(
        || {
            path.file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        },
        |file| title_of(app, &file),
    )
}

/// Such as `Replay · 22.12.2026 21:38 · 150 MB · 0:30`.
pub fn details_of(app: &App, file: &ClipFile) -> String {
    let details = clip_texts::details(file, &app.texts());
    match app.clips.length(file) {
        length if length.is_empty() => details,
        length => format!("{details} · {length}"),
    }
}

/// Looks at a game with the list of all clips. `None` if there is no such game.
pub fn with_game<R>(app: &App, key: &str, look: impl FnOnce(&Game, &[ClipFile]) -> R) -> Option<R> {
    let games = app.clips.games.borrow();
    let game = games.iter().find(|game| game.key == key)?;
    Some(look(game, &app.clips.files.borrow()))
}

/// Reads the covers again. A new one may have the same path as the old one.
pub fn covers_changed(app: &App) {
    app.clips.pictures.forget_covers();
    app.game_colors.forget();
    refresh(app);
}

/// Updates everything that shows this file.
pub fn picture_loaded(app: &App, path: &Path) {
    let page = &app.clips;
    let (files, games) = (page.files.borrow(), page.games.borrow());
    if let Some(index) = files.iter().position(|file| file.path == path) {
        editor::clip_picture_loaded(app, index);
        page.update(index, |clip| {
            clip.length = page.length(&files[index]).into();
            clip.preview = page.pictures.preview(path);
        });
    }
    let shows_file = |game: &Game| {
        game.cover.as_deref() == Some(path)
            || game.icon.as_deref() == Some(path)
            || game
                .clips
                .first()
                .is_some_and(|&index| files[index].path == path)
    };
    for game in games.iter().filter(|game| shows_file(game)) {
        let row = page.game_views.iter().position(|view| view.key == game.key);
        if let Some((row, mut view)) =
            row.and_then(|row| Some((row, page.game_views.row_data(row)?)))
        {
            view.cover = page.game_picture(game, &files);
            view.icon = page.game_icon(game);
            page.game_views.set_row_data(row, view);
        }
        editor::folder_picture_loaded(app, game);
        if app.ui.global::<ClipsState>().get_game() == game.key {
            accent::show(app);
        }
    }
}

/// The picture of a folder and its file, once that is loaded.
pub fn picture_of_game(app: &App, key: &str) -> Option<(PathBuf, Image)> {
    let pictures = &app.clips.pictures;
    with_game(app, key, |game, files| {
        if let Some(cover) = &game.cover {
            return Some((cover.clone(), pictures.cover(cover)?));
        }
        let newest = &files[*game.clips.first()?].path;
        let preview = pictures.preview(newest);
        (preview.size().width > 0).then(|| (newest.clone(), preview))
    })
    .flatten()
}

/// Opens a game, all clips, or the favourites.
fn open(app: &App, key: &str, only_favourites: bool) {
    let state = app.ui.global::<ClipsState>();
    state.set_game(key.into());
    state.set_only_favourites(only_favourites);
    state.set_search("".into());
    state.set_kind(0);
    app.clips.visible.start_over();
    show(app);
}

fn choose_cover(game: String) {
    let mut filter = String::new();
    with_app(|app| filter = app.texts().get("clips.pictures"));
    std::thread::spawn(move || {
        let chosen = shell::pick_file(&filter, &covers::FORMATS).and_then(|picture| {
            let Some(picture) = picture else {
                return Ok(());
            };
            covers::choose(&game, &picture)?;
            in_window(covers_changed);
            Ok(())
        });
        if let Err(error) = chosen {
            report(&error);
        }
    });
}

fn play(app: &App, id: i32) {
    if let Some(path) = path_of(app, id) {
        viewer::open(app, path);
    }
}

fn edit(app: &App, id: i32) {
    if let Some(file) = file_at(app, id) {
        edit_file(app, &file);
    }
}

pub fn edit_file(app: &App, file: &ClipFile) {
    let game = game_name(file, &app.clips.games.borrow()).to_owned();
    editor::open(app, file.path.clone(), title_of(app, file), game);
}

/// Opens the last edited clip, else the newest draft, else the newest clip.
pub fn edit_latest(app: &App) -> bool {
    let chosen = {
        let files = app.clips.files.borrow();
        let last = editor::last_path(app);
        last.and_then(|path| files.iter().find(|file| file.path == path))
            .or_else(|| files.iter().find(|file| app.clips.has_draft(file)))
            .or_else(|| files.first())
            .cloned()
    };
    let Some(file) = chosen else {
        return false;
    };
    edit_file(app, &file);
    true
}

/// Runs a file operation and shows its problem, if there is one.
pub fn run(path: PathBuf, action: impl FnOnce(&Path) -> anyhow::Result<()> + Send + 'static) {
    std::thread::spawn(move || {
        let _com = ComGuard::for_shell();
        if let Err(error) = action(&path) {
            report(&error);
        }
    });
}

pub fn report(error: &anyhow::Error) {
    let reason = format!("{error:#}");
    in_window(move |app| app.toasts.problem(app, "clips.failed", &reason));
}

impl ClipsPage {
    pub fn pictures(&self) -> &ClipPictures {
        &self.pictures
    }

    pub fn files(&self) -> Ref<'_, Vec<ClipFile>> {
        self.files.borrow()
    }

    pub fn games(&self) -> Ref<'_, Vec<Game>> {
        self.games.borrow()
    }

    /// Brings clips into the order that the user wants.
    fn sort(&self, clips: &mut [usize], texts: &Texts) {
        let games = self.games();
        let title = |file: &ClipFile| clip_title(file, &games, texts);
        self.order.get().sort(&self.files(), clips, title);
    }

    /// The clips of a folder in that order.
    pub fn sorted(&self, game: &Game, texts: &Texts) -> Vec<usize> {
        let mut clips = game.clips.clone();
        self.sort(&mut clips, texts);
        clips
    }

    pub fn grid(&self) -> &ClipGrid {
        &self.grid
    }
}
