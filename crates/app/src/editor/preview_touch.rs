//! Moves and enlarges the video with the mouse, right in the preview. A chosen
//! zoom comes first, otherwise it is the whole picture at the playhead.

use shadowcut_editor::{Crop, Gesture, HIGHEST_ZOOM, Item, PicturePiece};
use slint::ComponentHandle;

use super::session::Session;
use super::with_session;
use crate::app::App;
use crate::ui::EditorState;

pub fn connect(app: &App) {
    let state = app.ui.global::<EditorState>();
    state.on_enlarge(|times, x, y| {
        with_session(|app, session| session.enlarge(app, times, (x, y)));
    });
    state.on_pan(|x, y| with_session(|app, session| session.pan(app, x, y)));
    state.on_show_whole(|| with_session(|app, session| session.show_whole(app)));
}

impl Session {
    /// The picture at the playhead, and the time of the footage. After the end,
    /// the last picture remains.
    pub(super) fn seen_picture(&self) -> Option<(&PicturePiece, i64)> {
        let edit = self.edit();
        let time = self.position.min(edit.length() - 1);
        let (span, piece) = edit.picture_at(time)?;
        Some((piece, piece.source.start + time - span.start))
    }

    /// Whether there is more of the picture than the preview shows.
    pub(super) fn can_pan(&self) -> bool {
        let seen = self.seen_picture();
        self.selected_zoom.is_some() || seen.is_some_and(|(piece, _)| piece.style.crop.factor > 1.0)
    }

    /// Comes closer to a place of the preview, or goes back. Places are
    /// fractions of the shown picture.
    fn enlarge(&mut self, app: &App, times: f32, (x, y): (f32, f32)) {
        if let Some(zoom) = self.selected_zoom {
            self.change_zoom(app, zoom, |zooms, index| {
                zooms.enlarge(index, times, (x, y))
            });
            return;
        }
        // A zoom at this time only shows a part of the frame.
        self.change_seen(app, |crop, (left, top, size)| {
            let factor = (crop.factor * times).clamp(1.0, HIGHEST_ZOOM);
            crop.enlarge(factor, (left + x * size, top + y * size));
        });
    }

    fn pan(&mut self, app: &App, x: f32, y: f32) {
        if let Some(zoom) = self.selected_zoom {
            self.change_zoom(app, zoom, |zooms, index| zooms.pan(index, x, y));
            return;
        }
        self.change_seen(app, |crop, (_, _, size)| crop.pan(x * size, y * size));
    }

    /// Returns to the usual size and place.
    fn show_whole(&mut self, app: &App) {
        self.gesture_done();
        if let Some(zoom) = self.selected_zoom {
            self.change_zoom(app, zoom, |zooms, index| zooms.reset(index));
        } else {
            self.change_seen(app, |crop, _| *crop = Crop::default());
        }
        self.gesture_done();
    }

    /// Changes the place of the picture at the playhead. `change` also receives
    /// the left, the top and the size of what a zoom shows of the frame.
    fn change_seen(&mut self, app: &App, change: impl FnOnce(&mut Crop, (f32, f32, f32))) {
        let Some((piece, time)) = self.seen_picture() else {
            return;
        };
        let id = piece.id;
        let area = piece.zooms.area_at(time);
        let mut crop = piece.style.crop;
        change(&mut crop, (area.x, area.y, area.width));
        let has_changed = self.project.history.change_during(Gesture::Place, |edit| {
            edit.for_pictures(&[id], |piece| piece.style.crop = crop);
        });
        if !has_changed {
            return;
        }
        // The panel shows what the mouse changes.
        if !self.chosen_pictures().contains(&id) {
            self.selection = vec![Item::Picture(id)];
        }
        self.edit_changed(app);
    }
}
