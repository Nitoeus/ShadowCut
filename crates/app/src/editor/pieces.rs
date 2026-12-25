//! What can be done with the selected pieces.

use shadowcut_editor::{ClipEdit, Gesture, Item, LOUDEST, Span};

use super::session::Session;
use super::settings::stop_typing;
use crate::app::App;

/// How long a fade lasts that was switched on in the menu.
const NEW_FADE: i64 = 1_000_000;
/// Around the original volume, the slider jumps to exactly that.
const VOLUME_REACH: f32 = 0.04;

/// Volumes near the original one become exactly that.
pub fn rounded_volume(volume: f32) -> f32 {
    if (volume - 1.0).abs() < VOLUME_REACH {
        1.0
    } else {
        volume.clamp(0.0, LOUDEST)
    }
}

impl Session {
    pub fn select(&mut self, app: &App, items: Vec<Item>) {
        stop_typing(app);
        self.selection = items;
        self.selected_zoom = None;
        self.show(app);
    }

    pub fn select_all(&mut self, app: &App) {
        let all = self.edit().items().into_iter().map(|(item, _)| item);
        self.select(app, all.collect());
    }

    /// The selected pieces, and the sounds of selected pictures while these are
    /// linked.
    pub fn affected(&self) -> Vec<Item> {
        self.with_sounds(&self.selection)
    }

    fn with_sounds(&self, items: &[Item]) -> Vec<Item> {
        if !self.is_linked {
            return items.to_vec();
        }
        let (pictures, sounds): (Vec<_>, Vec<_>) = items
            .iter()
            .partition(|item| matches!(item, Item::Picture(_)));
        let mut all = self.edit().with_linked(&pictures);
        all.extend(sounds.into_iter().filter(|item| !pictures.contains(item)));
        all.sort_by_key(|item| match *item {
            Item::Picture(id) => (0, id),
            Item::Sound(track, id) => (track + 1, id),
        });
        all.dedup();
        all
    }

    /// The selected pieces at the playhead, or everything that is there.
    fn at_playhead(&self) -> Vec<Item> {
        let is_there = |item: &Item| {
            let span = self.edit().span_of(*item);
            span.is_some_and(|span| span.contains(self.position))
        };
        let selected: Vec<_> = self.affected().into_iter().filter(is_there).collect();
        if !selected.is_empty() {
            return selected;
        }
        // Music is only divided if it is selected.
        let all = self.edit().items().into_iter().map(|(item, _)| item);
        all.filter(|item| is_there(item) && !self.edit().is_free(*item))
            .collect()
    }

    /// Divides pieces at the playhead.
    pub fn split_here(&mut self, app: &App) {
        let (items, time) = (self.at_playhead(), self.position);
        let mut added = Vec::new();
        self.project
            .history
            .change(|edit| added = edit.split(&items, time));
        if added.is_empty() {
            app.toasts.problem(app, "editor.cannot_split", "");
            return;
        }
        if !self.selection.is_empty() {
            self.selection = added;
        }
        self.selected_zoom = None;
        self.edit_changed(app);
    }

    /// Removes what the pieces at the playhead have on one side of it.
    pub fn delete_side(&mut self, app: &App, is_right: bool) {
        let (items, time) = (self.at_playhead(), self.position);
        let start = items.iter().find_map(|&item| match item {
            Item::Picture(_) => self.edit().span_of(item),
            Item::Sound(..) => None,
        });
        let is_linked = self.is_linked;
        let mut has_split = false;
        let has_changed = self.project.history.change(|edit| {
            let added = edit.split(&items, time);
            has_split = !added.is_empty();
            if !has_split {
                return;
            }
            let side = if is_right { added } else { items };
            let side = if is_linked {
                let is_picture = |item: &&Item| matches!(item, Item::Picture(_));
                let pictures: Vec<_> = side.iter().filter(is_picture).copied().collect();
                let mut all = edit.with_linked(&pictures);
                all.extend(side);
                all
            } else {
                side
            };
            edit.delete(&side, is_linked);
        });
        if !has_split || !has_changed {
            app.toasts.problem(app, "editor.cannot_split", "");
            return;
        }
        self.edit_changed(app);
        if let (false, Some(start)) = (is_right, start) {
            self.seek(app, start.start);
        }
    }

    pub fn delete_selection(&mut self, app: &App) {
        if self.remove_zoom(app) || self.selection.is_empty() {
            return;
        }
        let (items, is_linked) = (self.affected(), self.is_linked);
        self.change_or_explain(app, |edit| edit.delete(&items, is_linked));
    }

    pub fn keep_selection(&mut self, app: &App) {
        let items = self.affected();
        if !items.is_empty() {
            self.change_or_explain(app, |edit| edit.keep_only(&items));
        }
    }

    /// Lets the new clip start or end at the playhead.
    pub fn trim_here(&mut self, app: &App, is_end: bool) {
        let (here, end) = (self.position, self.edit().content_end());
        // It already starts or ends here.
        if here == if is_end { end } else { 0 } {
            return;
        }
        let kept = if is_end {
            Span::between(0, here)
        } else {
            Span::between(here, end)
        };
        self.change_or_explain(app, |edit| edit.keep_between(kept));
        if !is_end {
            self.seek(app, 0);
        }
    }

    pub fn copy(&mut self, app: &App) {
        if !self.selection.is_empty() {
            self.copied = Some(self.edit().copy(&self.affected()));
            self.show(app);
        }
    }

    /// Inserts what was copied at the playhead, or at the nearest place between
    /// two pictures.
    pub fn paste(&mut self, app: &App) {
        let Some(copied) = self.copied.clone() else {
            return;
        };
        let (time, is_linked) = (self.position, self.is_linked);
        let edit = self.edit();
        let index = match edit.picture_at(time) {
            Some((span, piece)) => {
                let index = edit.picture_index(piece.id).unwrap_or(0);
                index + usize::from(time - span.start > span.length() / 2)
            }
            None => edit.pictures().len(),
        };
        self.add(app, |edit| edit.insert(&copied, index, time, is_linked));
    }

    pub fn duplicate(&mut self, app: &App) {
        let (items, is_linked) = (self.affected(), self.is_linked);
        if !items.is_empty() {
            self.add(app, |edit| edit.duplicate(&items, is_linked));
        }
    }

    /// Selects the new pieces and goes to where they start.
    fn add(&mut self, app: &App, add: impl FnOnce(&mut ClipEdit) -> Vec<Item>) {
        let mut added = Vec::new();
        self.project.history.change(|edit| added = add(edit));
        let starts = added.iter().filter_map(|&item| self.edit().span_of(item));
        let start = starts.map(|span| span.start).min();
        self.selection = added;
        self.selected_zoom = None;
        self.edit_changed(app);
        if let Some(start) = start {
            self.seek(app, start);
        }
    }

    /// The sounds that the slider and the fades change.
    pub fn affected_sounds(&self) -> Vec<Item> {
        let mut items = self.affected();
        items.retain(|item| matches!(item, Item::Sound(..)));
        items
    }

    pub fn set_piece_volume(&mut self, app: &App, volume: f32) {
        let (items, volume) = (self.affected_sounds(), rounded_volume(volume));
        self.project.history.change_during(Gesture::Sounds, |edit| {
            edit.for_sounds(&items, |piece| piece.volume = volume);
        });
        self.edit_changed(app);
    }

    /// Silences the chosen sounds, or brings them back.
    pub fn toggle_silence(&mut self, app: &App) {
        let is_silent = self.sound_state().volume <= 0.0;
        self.set_piece_volume(app, if is_silent { 1.0 } else { 0.0 });
        self.gesture_done();
    }

    /// Lets the chosen sounds start or end softly, or at once again.
    pub fn toggle_fade(&mut self, app: &App, is_end: bool) {
        let items = self.affected_sounds();
        let state = self.sound_state();
        let has_fade = if is_end {
            state.fades_out
        } else {
            state.fades_in
        };
        self.project.history.change(|edit| {
            edit.for_sounds(&items, |piece| {
                let fade = if has_fade {
                    0
                } else {
                    NEW_FADE.min(piece.source.length() / 2)
                };
                piece.set_fade(is_end, fade);
            });
        });
        self.edit_changed(app);
    }

    /// What the chosen sounds have in common.
    pub fn sound_state(&self) -> SoundState {
        let mut state = SoundState {
            volume: 0.0,
            fades_in: true,
            fades_out: true,
            fade_in: 0,
            fade_out: 0,
            longest: 0,
        };
        for item in self.affected_sounds() {
            let Item::Sound(track, id) = item else {
                continue;
            };
            let track = self.edit().tracks.get(track);
            if let Some(piece) = track.and_then(|track| track.piece(id)) {
                state.volume = state.volume.max(piece.volume);
                state.fades_in &= piece.fade_in > 0;
                state.fades_out &= piece.fade_out > 0;
                let length = piece.source.length();
                state.fade_in = state.fade_in.max(piece.fade_in.min(length));
                state.fade_out = state.fade_out.max(piece.fade_out.min(length));
                state.longest = state.longest.max(length);
            }
        }
        state
    }

    fn change_or_explain(&mut self, app: &App, change: impl FnOnce(&mut ClipEdit)) {
        let footage = &self.project.footage;
        let has_changed = self.project.history.change(|edit| {
            change(edit);
            footage.hide_unused(edit);
        });
        if has_changed {
            self.edit_changed(app);
        } else {
            app.toasts.problem(app, "editor.too_short", "");
        }
    }
}

/// The volume and the fades of the chosen sounds.
pub struct SoundState {
    pub volume: f32,
    pub fades_in: bool,
    pub fades_out: bool,
    /// The longest fades, in microseconds.
    pub fade_in: i64,
    pub fade_out: i64,
    /// The length of the longest sound, or 0 without one.
    pub longest: i64,
}
