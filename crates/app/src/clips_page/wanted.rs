//! Which pictures are loaded. Those of clips far away would only cost memory.

use std::cell::Cell;
use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Duration;

use slint::{Image, Timer, TimerMode};

use super::RECENT_CLIPS;
use crate::app::{App, with_app};
use crate::clip_files::ClipFile;
use crate::clip_library::Game;
use crate::clip_pictures::Wanted;
use crate::editor;

/// So many clips before and after the visible ones are loaded as well.
const MARGIN: usize = 24;
/// Until the window tells how many lines it shows.
const USUAL_LINES: usize = 6;
/// A list that moves asks for pictures this often.
const PAUSE: Duration = Duration::from_millis(120);

/// The visible part of a list.
#[derive(Default)]
pub struct Visible {
    first: Cell<usize>,
    lines: Cell<usize>,
    pause: Timer,
}

impl Visible {
    /// Remembers what is visible, and loads that soon. No lines means that their
    /// number is not known yet.
    pub fn changed(&self, first: i32, lines: i32, load: fn(&App)) {
        let before = (self.first.get(), self.lines.get());
        self.first.set(first.max(0) as usize);
        if lines > 0 {
            self.lines.set(lines as usize);
        }
        if (self.first.get(), self.lines.get()) != before && !self.pause.running() {
            self.pause
                .start(TimerMode::SingleShot, PAUSE, move || with_app(load));
        }
    }

    /// The list shows something else, from its start.
    pub fn start_over(&self) {
        self.first.set(0);
    }

    /// The visible places of a list, and those around them.
    pub fn near(&self, columns: usize, length: usize) -> [Vec<usize>; 2] {
        let lines = self.lines.get().max(USUAL_LINES);
        let first = (self.first.get() * columns).min(length);
        let end = (first + lines * columns).min(length);
        let after = end..(end + MARGIN).min(length);
        let before = first.saturating_sub(MARGIN)..first;
        [(first..end).collect(), after.chain(before.rev()).collect()]
    }
}

/// Loads what the pages show of the clips, the most important first.
pub fn load(app: &App) {
    let page = &app.clips;
    let listed = page.listed.borrow();
    let [seen, around] = page.visible.near(page.grid.columns(), listed.len());
    let clips = |places: Vec<usize>| places.into_iter().map(|place| listed[place]).collect();
    load_lists(app, clips(seen), clips(around));
}

/// Loads these clips, and what other pages may show at any time in between.
pub fn load_lists(app: &App, seen: Vec<usize>, around: Vec<usize>) {
    let wanted = {
        let (files, games) = (app.clips.files(), app.clips.games());
        let clips = |places: Vec<usize>| {
            let files = &files;
            let files = places.into_iter().filter_map(|place| files.get(place));
            files.cloned().map(Wanted::Clip)
        };
        let recent = files.iter().take(1 + RECENT_CLIPS).cloned();
        let mut wanted: Vec<Wanted> = recent.map(Wanted::Clip).collect();
        wanted.extend(files.first().cloned().map(Wanted::Large));
        wanted.extend(clips(seen));
        wanted.extend(of_games(&games, &files));
        wanted.extend(clips(around));
        wanted
    };
    let gone = app.clips.pictures.make_room(&wanted);
    if !gone.is_empty() {
        take_away(app, &gone.into_iter().collect());
    }
    app.clips.pictures.load(wanted);
}

/// What the folders show: their icons, and their covers or newest clips.
fn of_games(games: &[Game], files: &[ClipFile]) -> Vec<Wanted> {
    let pictures = games.iter().filter_map(|game| {
        let cover = game.cover.clone().map(Wanted::Cover);
        cover.or_else(|| Some(Wanted::Clip(files[*game.clips.first()?].clone())))
    });
    let icons = games.iter().filter_map(|game| game.icon.clone());
    pictures.chain(icons.map(Wanted::Icon)).collect()
}

/// The long lists would keep the pictures alive.
fn take_away(app: &App, gone: &HashSet<PathBuf>) {
    let places: Vec<usize> = {
        let files = app.clips.files();
        let is_gone = |&place: &usize| gone.contains(&files[place].path);
        (0..files.len()).filter(is_gone).collect()
    };
    for place in places {
        let grid = &app.clips.grid;
        grid.update(place as i32, |clip| clip.preview = Image::default());
        editor::clip_picture_loaded(app, place);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_what_is_visible_first() {
        let visible = Visible::default();
        visible.first.set(20);
        visible.lines.set(8);
        let [seen, around] = visible.near(4, 1000);
        assert_eq!((seen[0], seen.len()), (80, 32));
        assert_eq!((around[0], around[MARGIN], around.len()), (112, 79, 48));
        // The list became shorter.
        let [seen, around] = visible.near(4, 60);
        assert!(seen.is_empty());
        assert_eq!((around[0], around.len()), (59, MARGIN));
        let [seen, around] = Visible::default().near(4, 3);
        assert_eq!((seen.len(), around.len()), (3, 0));
    }
}
