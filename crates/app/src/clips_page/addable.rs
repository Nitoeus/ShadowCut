//! The clips that the editor can add to the open one.

use std::cell::RefCell;
use std::rc::Rc;

use slint::{ComponentHandle, ModelRc, VecModel};

use super::wanted::{self, Visible};
use crate::app::{App, with_app};
use crate::clip_library::{self, Filter};
use crate::clip_texts::{self, clip_title};
use crate::ui::{AddClipState, Clip};

#[derive(Default)]
pub struct Addable {
    pub(super) views: Rc<VecModel<Clip>>,
    /// Their places in the list of all clips.
    listed: RefCell<Vec<usize>>,
    visible: Visible,
}

pub fn connect(app: &App) {
    let state = app.ui.global::<AddClipState>();
    state.set_clips(ModelRc::from(Rc::clone(&app.clips.addable.views)));
    state.on_scrolled(|first, rows| {
        with_app(|app| app.clips.addable.visible.changed(first, rows, load));
    });
}

/// Lists them, those of the open game first.
pub fn show(app: &App) {
    let state = app.ui.global::<AddClipState>();
    let page = &app.clips;
    {
        let (files, games) = (page.files(), page.games());
        let texts = app.texts();
        let filter = Filter {
            search: state.get_search().to_string(),
            ..Filter::default()
        };
        let game = clip_library::game_key(&state.get_game());
        let mut clips = clip_library::select(&files, &filter, |file| {
            clip_texts::searched(file, &games, &texts)
        });
        clips.sort_by_key(|&index| clip_library::game_key(&files[index].game) != game);
        let views = clips.iter().map(|&index| Clip {
            title: clip_title(&files[index], &games, &texts).into(),
            ..page.view(index, &files[index], &texts)
        });
        page.addable.views.set_vec(views.collect::<Vec<_>>());
        page.addable.listed.replace(clips);
    }
    load(app);
}

fn load(app: &App) {
    let addable = &app.clips.addable;
    let listed = addable.listed.borrow();
    let [seen, around] = addable.visible.near(1, listed.len());
    let clips = |places: Vec<usize>| places.into_iter().map(|place| listed[place]).collect();
    wanted::load_lists(app, clips(seen), clips(around));
}
