//! Shows parts of the picture larger.

use shadowcut_editor::{ClipEdit, Gesture, HIGHEST_ZOOM, Item, LOWEST_ZOOM, Span, Zoom, Zooms};

use super::session::Session;
use super::settings::stop_typing;
use crate::app::App;
use crate::ui::ZoomGrab;

/// How long a zoom lasts that starts at the playhead.
pub const NEW_ZOOM: i64 = 3_000_000;

/// A zoom of one picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChosenZoom {
    pub picture: u32,
    index: usize,
}

impl ChosenZoom {
    pub fn of(self, edit: &ClipEdit) -> Option<&Zoom> {
        edit.picture(self.picture)?.zooms.get(self.index)
    }

    /// When it is visible, and the room it has, within a part of the footage.
    pub fn times(self, edit: &ClipEdit, limits: Span) -> Option<(Span, Span)> {
        let zooms = &edit.picture(self.picture)?.zooms;
        let shown = zooms.get(self.index)?.span.within(limits);
        Some((shown, zooms.room(self.index, limits)))
    }
}

/// All zooms that are visible, with their places on the timeline.
pub fn visible_zooms(edit: &ClipEdit) -> Vec<(ChosenZoom, Span)> {
    let mut visible = Vec::new();
    for (span, piece) in edit.placed() {
        for (index, zoom) in piece.zooms.iter().enumerate() {
            let shown = zoom.span.within(piece.source);
            if !shown.is_empty() {
                let offset = span.start - piece.source.start;
                let chosen = ChosenZoom {
                    picture: piece.id,
                    index,
                };
                visible.push((
                    chosen,
                    Span::between(shown.start + offset, shown.end + offset),
                ));
            }
        }
    }
    visible
}

impl Session {
    /// Shows the picture larger from the playhead on, or chooses the zoom that
    /// is already there.
    pub fn add_zoom(&mut self, app: &App) {
        let time = self.position.min(self.edit().length() - 1);
        let Some((span, piece)) = self.edit().picture_at(time) else {
            return;
        };
        let (picture, source) = (piece.id, piece.source);
        let here = source.start + time - span.start;
        let next = piece.zooms.iter().map(|zoom| zoom.span.start);
        let end = next.filter(|&start| start > here).min();
        let existing = piece.zooms.iter().position(|z| z.span.contains(here));
        if let Some(index) = existing {
            self.choose_zoom(app, ChosenZoom { picture, index });
            return;
        }

        let end = end.unwrap_or(source.end).min(source.end);
        let new = Span {
            start: here,
            end: end.min(here + NEW_ZOOM),
        };
        let mut added = None;
        self.project.history.change(|edit| {
            added = edit.zooms_mut(picture).and_then(|zooms| zooms.insert(new));
        });
        match added {
            Some(index) => {
                self.edit_changed(app);
                self.choose_zoom(app, ChosenZoom { picture, index });
            }
            None => app.toasts.problem(app, "editor.zoom_too_short", ""),
        }
    }

    pub fn select_zoom(&mut self, app: &App, number: i32) {
        if let Some(zoom) = self.zoom_number(number) {
            self.choose_zoom(app, zoom);
        }
    }

    fn zoom_number(&self, number: i32) -> Option<ChosenZoom> {
        let zooms = visible_zooms(self.edit());
        let (zoom, _) = zooms.get(usize::try_from(number).ok()?)?;
        Some(*zoom)
    }

    fn choose_zoom(&mut self, app: &App, zoom: ChosenZoom) {
        stop_typing(app);
        self.selection.clear();
        self.selected_zoom = Some(zoom);
        self.look_at_zoom(app, zoom);
        self.show(app);
    }

    /// Goes to where a zoom is complete, so its effect is visible.
    fn look_at_zoom(&mut self, app: &App, zoom: ChosenZoom) {
        if self.is_playing {
            return;
        }
        let time = self.complete_time(zoom);
        if let Some(time) = time.filter(|&time| time != self.position) {
            self.seek(app, time);
        }
    }

    /// The nearest time of the timeline at which a zoom is complete.
    fn complete_time(&self, zoom: ChosenZoom) -> Option<i64> {
        let mut placed = self.edit().placed();
        let (span, piece) = placed.find(|(_, piece)| piece.id == zoom.picture)?;
        let offset = span.start - piece.source.start;
        let time = piece
            .zooms
            .complete_at(zoom.index, self.position - offset)?
            .clamp(piece.source.start, piece.source.end - 1);
        Some(time + offset)
    }

    /// Moves a zoom or one of its ends to a place of the timeline. The playhead
    /// stays, so that things can still jump to it.
    pub fn drag_zoom(&mut self, app: &App, number: i32, grab: ZoomGrab, at: f32) {
        let Some(zoom) = self.zoom_number(number) else {
            return;
        };
        let edit = self.edit();
        let (Some(piece), Some(span)) = (
            edit.picture(zoom.picture),
            edit.span_of(Item::Picture(zoom.picture)),
        ) else {
            return;
        };
        let limits = piece.source;
        let offset = span.start - limits.start;
        let Some((shown, _)) = zoom.times(edit, limits) else {
            return;
        };
        self.stop(app);
        if self.selected_zoom != Some(zoom) {
            stop_typing(app);
            self.selection.clear();
            self.selected_zoom = Some(zoom);
        }

        // Moved as a whole, either end may jump to something.
        let length = if grab == ZoomGrab::Whole {
            shown.length()
        } else {
            0
        };
        let (time, guide) = self.snapped(app, at, length);
        self.overlay.guide = guide;
        let time = time - offset;
        self.project.history.change_during(Gesture::Zoom, |edit| {
            if let Some(zooms) = edit.zooms_mut(zoom.picture) {
                match grab {
                    ZoomGrab::Whole => zooms.move_to(zoom.index, time, limits),
                    ZoomGrab::Start => zooms.resize(zoom.index, false, time, limits),
                    ZoomGrab::End => zooms.resize(zoom.index, true, time, limits),
                }
            }
        });
        self.edit_changed(app);
        if let Some(time) = self.dragged_time(zoom, grab, limits) {
            self.player.seek(time + offset);
        }
    }

    /// What the preview shows of a zoom that is being moved.
    fn dragged_time(&self, zoom: ChosenZoom, grab: ZoomGrab, limits: Span) -> Option<i64> {
        let (shown, _) = zoom.times(self.edit(), limits)?;
        Some(match grab {
            ZoomGrab::Whole => (shown.start + shown.end) / 2,
            ZoomGrab::Start => shown.start,
            ZoomGrab::End => (shown.end - self.info().frame_length()).max(shown.start),
        })
    }

    /// The mouse let go of a zoom.
    pub fn drop_zoom(&mut self, app: &App) {
        self.overlay.guide = None;
        self.gesture_done();
        self.show(app);
        self.seek(app, self.position);
    }

    pub fn set_zoom(&mut self, app: &App, factor: f32) {
        if let Some(zoom) = self.selected_zoom {
            let factor = factor.clamp(LOWEST_ZOOM, HIGHEST_ZOOM);
            self.change_zoom(app, zoom, |zooms, index| zooms.set_factor(index, factor));
        }
    }

    pub(super) fn change_zoom(
        &mut self,
        app: &App,
        zoom: ChosenZoom,
        change: impl FnOnce(&mut Zooms, usize),
    ) {
        let has_changed = self.project.history.change_during(Gesture::Zoom, |edit| {
            if let Some(zooms) = edit.zooms_mut(zoom.picture) {
                change(zooms, zoom.index);
            }
        });
        if has_changed {
            self.edit_changed(app);
            self.look_at_zoom(app, zoom);
        }
    }

    /// Removes the chosen zoom, if there is one.
    pub fn remove_zoom(&mut self, app: &App) -> bool {
        let Some(zoom) = self.selected_zoom.take() else {
            return false;
        };
        self.project.history.change(|edit| {
            if let Some(zooms) = edit.zooms_mut(zoom.picture) {
                zooms.remove(zoom.index);
            }
        });
        self.edit_changed(app);
        true
    }
}
