use std::cell::{Cell, Ref, RefCell};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use shadowcut_i18n::Texts;
use shadowcut_platform::{ComGuard, steam_games};
use slint::{ComponentHandle, Image, Model, ModelRc, VecModel};

use crate::accent;
use crate::app::{App, clock, in_window, with_app};
use crate::app_icons;
use crate::clip_drag::{self, Dragging};
use crate::clip_files::{self, ClipFile, ClipKind, Found};
use crate::clip_grid::ClipGrid;
use crate::clip_library::{self, Filter, Game, SortOrder};
use crate::clip_moves::Move;
use crate::clip_pictures::{ClipPictures, Wanted};
use crate::clip_selection::{self, Selection};
use crate::clip_texts::{
    self, card_title, clip_title, counted, day_name, game_name, game_title, summary,
};
use crate::covers;
use crate::drafts::{self, DraftStore};
use crate::editor;
use crate::favourites::Favourites;
use crate::folder_selection::{self, FolderSelection};
use crate::live_preview;
use crate::online_covers::{self, Asked};
use crate::pinned_folders;
use crate::shell::{self, Day};
use crate::ui::{AddClipState, AppState, Clip, ClipsState, FileRow, GameView, Page};
use crate::viewer;

/// Previews of older clips would only cost memory.
const MOST_PREVIEWS: usize = 100;
/// How many clips the record page shows below the newest one.
const RECENT_CLIPS: usize = 3;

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
    latest_views: Rc<VecModel<Clip>>,
    recent_views: Rc<VecModel<Clip>>,
    game_views: Rc<VecModel<GameView>>,
    /// The clips that can be added in the editor.
    addable_views: Rc<VecModel<Clip>>,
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
    /// Counts the searches, so results of an older one are dropped.
    search: Arc<AtomicU64>,
}

pub fn connect(app: &App) {
    let state = app.ui.global::<ClipsState>();
    state.set_lines(app.clips.grid.lines());
    state.set_latest(ModelRc::from(Rc::clone(&app.clips.latest_views)));
    state.set_recent(ModelRc::from(Rc::clone(&app.clips.recent_views)));
    state.set_games(ModelRc::from(Rc::clone(&app.clips.game_views)));
    let addable = ModelRc::from(Rc::clone(&app.clips.addable_views));
    app.ui.global::<AddClipState>().set_clips(addable);
    state.on_changed(|| with_app(show));
    state.on_fit(|columns| with_app(|app| app.clips.grid.fit(columns as usize)));
    state.on_open_game(|key| with_app(|app| open_game(app, &key)));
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
    std::thread::spawn(move || {
        let found = clip_files::find(&folder);
        let mut games = clip_library::games(&found, &steam_games(), &pinned_folders::load());
        app_icons::find(&mut games);
        let drafts = DraftStore::for_user().keys();
        in_window(move |app| {
            if app.clips.search.load(Ordering::Relaxed) != search || clip_drag::holds_list(app) {
                return;
            }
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
                show_addable(app);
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

    let filter = Filter {
        game: open.map(|game| game.key.clone()),
        kind: kind_filter(state.get_kind()),
        search: state.get_search().to_string(),
    };
    let mut clips = clip_library::select(&files, &filter, |file| {
        game_title(game_name(file, &games), &texts)
    });
    if shows_favourites(app) {
        clips.retain(|&index| page.favourites.contains(&files[index].path));
    }
    page.sort(&mut clips, false, &texts);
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
    let size = files.iter().map(|file| file.size).sum();
    state.set_summary(summary(files.len(), size, &texts).into());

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
        Clip {
            title: card_title(file, &games, &texts).into(),
            details: clip_texts::card_details(file, has_days, &texts).into(),
            heading: heading.into(),
            selected: page.selection.contains(file),
            ..page.view(index, file, &texts)
        }
    });
    page.grid.show(views.collect());
    let recent = 0..files.len().min(1 + RECENT_CLIPS);
    let mut views: Vec<Clip> = recent
        .clone()
        .map(|index| Clip {
            title: clip_title(&files[index], &games, false, &texts).into(),
            ..page.view(index, &files[index], &texts)
        })
        .collect();
    page.recent_views
        .set_vec(views.split_off(views.len().min(1)));
    page.latest_views.set_vec(views);
    let views = games.iter().map(|game| GameView {
        key: game.key.as_str().into(),
        title: game_title(&game.title, &texts).into(),
        details: summary(game.clips.len(), game.size, &texts).into(),
        cover: page.game_picture(game, &files),
        icon: page.game_icon(game),
        pinned: game.is_pinned,
        selected: page.folder_selection.contains(&game.key),
    });
    page.game_views.set_vec(views.collect::<Vec<_>>());
    if let Some(key) = page.new_folder.take()
        && let Some(place) = games.iter().position(|game| game.key == key)
    {
        // The row starts with all clips.
        state.set_revealed(place as i32 + 1);
    }

    // Pictures of what is visible come first.
    let clip = |index: usize| Wanted::Clip(files[index].clone());
    let mut wanted: Vec<Wanted> = recent.map(clip).collect();
    wanted.extend(wanted_of_games(&games, &files));
    let first = clips.iter().take(MOST_PREVIEWS);
    wanted.extend(first.map(|&index| clip(index)));
    page.pictures.load(wanted);

    drop((files, games));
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

fn shows_favourites(app: &App) -> bool {
    let state = app.ui.global::<ClipsState>();
    state.get_kind() == state.get_favourites()
}

/// What the folders show: their icons, and their covers or newest clips.
fn wanted_of_games(games: &[Game], files: &[ClipFile]) -> Vec<Wanted> {
    let pictures = games.iter().filter_map(|game| {
        let cover = game.cover.clone().map(Wanted::Cover);
        cover.or_else(|| Some(Wanted::Clip(files[*game.clips.first()?].clone())))
    });
    let icons = games.iter().filter_map(|game| game.icon.clone());
    pictures.chain(icons.map(Wanted::Icon)).collect()
}

/// Lists the clips that the editor can add, those of the open game first.
pub fn show_addable(app: &App) {
    let state = app.ui.global::<AddClipState>();
    let page = &app.clips;
    let (files, games) = (page.files.borrow(), page.games.borrow());
    let texts = app.texts();
    let filter = Filter {
        search: state.get_search().to_string(),
        ..Filter::default()
    };
    let game = clip_library::game_key(&state.get_game());
    let mut clips = clip_library::select(&files, &filter, |file| {
        game_title(game_name(file, &games), &texts)
    });
    clips.sort_by_key(|&index| clip_library::game_key(&files[index].game) != game);
    let views = clips.iter().map(|&index| Clip {
        title: clip_title(&files[index], &games, false, &texts).into(),
        ..page.view(index, &files[index], &texts)
    });
    page.addable_views.set_vec(views.collect::<Vec<_>>());
    let wanted = clips.iter().take(MOST_PREVIEWS);
    page.pictures.load(
        wanted
            .map(|&index| Wanted::Clip(files[index].clone()))
            .collect(),
    );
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
    if shows_favourites(app) {
        show(app);
        return;
    }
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
    clip_title(file, &app.clips.games.borrow(), false, &app.texts())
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

fn open_game(app: &App, key: &str) {
    let state = app.ui.global::<ClipsState>();
    state.set_game(key.into());
    state.set_search("".into());
    state.set_kind(0);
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
    /// Changes what all lists show of a clip.
    fn update(&self, index: usize, change: impl Fn(&mut Clip)) {
        let id = index as i32;
        self.grid.update(id, &change);
        for views in [&self.latest_views, &self.recent_views, &self.addable_views] {
            let row = views.iter().position(|clip| clip.id == id);
            if let Some((row, mut clip)) = row.and_then(|row| Some((row, views.row_data(row)?))) {
                change(&mut clip);
                views.set_row_data(row, clip);
            }
        }
    }

    pub fn pictures(&self) -> &ClipPictures {
        &self.pictures
    }

    pub fn files(&self) -> Ref<'_, Vec<ClipFile>> {
        self.files.borrow()
    }

    pub fn games(&self) -> Ref<'_, Vec<Game>> {
        self.games.borrow()
    }

    /// What the list next to the editor shows of a folder.
    pub fn folder_row(&self, game: &Game, texts: &Texts) -> FileRow {
        let picture = self.game_icon(game);
        FileRow {
            key: game.key.as_str().into(),
            is_folder: true,
            id: -1,
            title: game_title(&game.title, texts).into(),
            details: summary(game.clips.len(), game.size, texts).into(),
            picture: if picture.size().width > 0 {
                picture
            } else {
                self.game_picture(game, &self.files())
            },
            ..FileRow::default()
        }
    }

    /// The same for a clip. It is below its folder, which already has the name
    /// of the game.
    pub fn clip_row(&self, index: usize, games: &[Game], texts: &Texts) -> FileRow {
        let file = &self.files()[index];
        let measure = if self.order.get().is_by_size() {
            texts.size(file.size)
        } else {
            self.length(file)
        };
        let parts = [clip_texts::when(file, texts), measure];
        let parts = parts.into_iter().filter(|part| !part.is_empty());
        FileRow {
            key: clip_library::game_key(&file.game).into(),
            id: index as i32,
            title: clip_title(file, games, true, texts).into(),
            kind: clip_texts::sign(file.kind),
            details: parts.collect::<Vec<_>>().join(" · ").into(),
            picture: self.pictures.preview(&file.path),
            has_draft: self.has_draft(file),
            ..FileRow::default()
        }
    }

    /// Loads what the list next to the editor shows, with the clips of the open
    /// folder.
    pub fn load_folder(&self, clips: &[usize]) {
        let (files, games) = (self.files(), self.games());
        let mut wanted = wanted_of_games(&games, &files);
        let first = clips.iter().take(MOST_PREVIEWS);
        wanted.extend(first.map(|&index| Wanted::Clip(files[index].clone())));
        self.pictures.load(wanted);
    }

    /// Brings clips into the order that the user wants.
    fn sort(&self, clips: &mut [usize], in_game: bool, texts: &Texts) {
        let games = self.games();
        let title = |file: &ClipFile| clip_title(file, &games, in_game, texts);
        self.order.get().sort(&self.files(), clips, title);
    }

    /// The clips of a folder in that order.
    pub fn sorted(&self, game: &Game, texts: &Texts) -> Vec<usize> {
        let mut clips = game.clips.clone();
        self.sort(&mut clips, true, texts);
        clips
    }

    pub fn grid(&self) -> &ClipGrid {
        &self.grid
    }

    /// What every list shows of a clip. They have their own titles.
    fn view(&self, index: usize, file: &ClipFile, texts: &Texts) -> Clip {
        Clip {
            id: index as i32,
            details: clip_texts::details(file, texts).into(),
            length: self.length(file).into(),
            kind: clip_texts::sign(file.kind),
            was_cut: self.originals.borrow().contains(&file.path),
            has_draft: self.has_draft(file),
            favourite: self.favourites.contains(&file.path),
            preview: self.pictures.preview(&file.path),
            ..Clip::default()
        }
    }

    /// The chosen or original cover, or else the newest clip.
    fn game_picture(&self, game: &Game, files: &[ClipFile]) -> Image {
        let cover = game.cover.as_ref();
        cover
            .and_then(|cover| self.pictures.cover(cover))
            .or_else(|| {
                let newest = *game.clips.first()?;
                Some(self.pictures.preview(&files[newest].path))
            })
            .unwrap_or_default()
    }

    fn game_icon(&self, game: &Game) -> Image {
        let icon = game.icon.as_ref();
        icon.and_then(|icon| self.pictures.icon(icon))
            .unwrap_or_default()
    }

    fn has_draft(&self, file: &ClipFile) -> bool {
        self.drafts.borrow().contains(&drafts::key(&file.path))
    }

    /// Such as `0:30`, or nothing until it is known.
    fn length(&self, file: &ClipFile) -> String {
        let length = self.pictures.duration(&file.path);
        length.map_or_else(String::new, |length| {
            clock(length.as_secs_f64().round() as u64)
        })
    }
}

fn kind_filter(index: i32) -> Option<ClipKind> {
    match index {
        1 => Some(ClipKind::Replay),
        2 => Some(ClipKind::Recording),
        3 => Some(ClipKind::Edited),
        _ => None,
    }
}
