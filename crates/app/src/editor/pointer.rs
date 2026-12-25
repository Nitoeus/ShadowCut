//! What the mouse does with the pieces of the timeline.

use shadowcut_editor::{ClipEdit, Gesture, Item, Span};
use slint::ComponentHandle;

use super::selection::{Row, piece_at, pieces_in, snap};
use super::session::Session;
use crate::app::App;
use crate::ui::{EditorState, Pointer};

/// How near the mouse must be to a notable time, in pixels.
const SNAP_REACH: f32 = 7.0;
/// The part at both ends of a piece that moves its edge, in pixels.
const EDGE_WIDTH: f32 = 8.0;
/// The size of the handles for fades, which are at the top of a sound.
const FADE_WIDTH: f32 = 8.0;
const FADE_HEIGHT: f32 = 15.0;
/// Edges this close, in microseconds, are at the same place.
const SAME_EDGE: i64 = 1_000;

/// What is below the mouse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Grab {
    Empty,
    Piece(Item),
    /// The start or the end of a piece.
    Edge(Item, bool),
    /// How long a sound takes to become loud, or silent at its end.
    Fade(Item, bool),
}

impl Grab {
    fn item(self) -> Option<Item> {
        match self {
            Self::Empty => None,
            Self::Piece(item) | Self::Edge(item, _) | Self::Fade(item, _) => Some(item),
        }
    }
}

/// Where the mouse went down.
pub struct Press {
    grab: Grab,
    row: i32,
    time: i64,
    /// Selected before, and still selected if the box adds to it.
    kept: Vec<Item>,
    has_moved: bool,
    /// The place in the order where moved pictures would land.
    drop: Option<usize>,
}

/// What the timeline shows only while the mouse is down.
#[derive(Default)]
pub struct Overlay {
    /// Pieces that are shown later than they are.
    pub shifted: Vec<Item>,
    pub by: i64,
    /// They float above the others.
    pub are_lifted: bool,
    /// The time to which something jumped.
    pub guide: Option<i64>,
    /// Where moved pictures would land.
    pub drop: Option<i64>,
    /// The part of the timeline that the box covers.
    pub marked: Option<Span>,
}

impl Session {
    /// The time that one pixel stands for.
    fn pixels(&self, app: &App, count: f32) -> i64 {
        let width = app.ui.global::<EditorState>().get_timeline_width().max(1.0);
        (self.view.span().length() as f64 * f64::from(count / width)) as i64
    }

    fn grab_at(&self, app: &App, row: i32, y: f32, at: f32) -> Grab {
        let edit = self.edit();
        let time = self.view.time_at(at);
        let Some((item, span)) =
            Row::from_number(row, &edit.order).and_then(|row| piece_at(edit, row, time))
        else {
            return Grab::Empty;
        };
        if let Some((fade_in, fade_out)) = self.fades_of(item)
            && y < FADE_HEIGHT
            && self.selection.contains(&item)
        {
            let reach = self.pixels(app, FADE_WIDTH);
            let distances = [span.start + fade_in, span.end - fade_out].map(|at| (at - time).abs());
            if distances[0].min(distances[1]) <= reach {
                return Grab::Fade(item, distances[1] < distances[0]);
            }
        }
        // The middle of a short piece must stay free to move it.
        let edge = self.pixels(app, EDGE_WIDTH).min(span.length() / 4);
        if time - span.start < edge {
            Grab::Edge(item, false)
        } else if span.end - time <= edge {
            Grab::Edge(item, true)
        } else {
            Grab::Piece(item)
        }
    }

    fn fades_of(&self, item: Item) -> Option<(i64, i64)> {
        let Item::Sound(track, id) = item else {
            return None;
        };
        let piece = self.edit().tracks.get(track)?.piece(id)?;
        Some(piece.heard_fades())
    }

    /// Shows with the pointer what could be grabbed.
    pub fn hover(&self, app: &App, row: i32, y: f32, at: f32) {
        let pointer = match self.grab_at(app, row, y, at) {
            Grab::Empty | Grab::Piece(_) => Pointer::Arrow,
            Grab::Edge(..) => Pointer::Edge,
            Grab::Fade(..) => Pointer::Fade,
        };
        app.ui.global::<EditorState>().set_pointer(pointer);
    }

    /// `adds` keeps what is already selected, and `draws` starts a box even on
    /// top of a piece.
    pub fn press(&mut self, app: &App, row: i32, y: f32, at: f32, (adds, draws): (bool, bool)) {
        self.release_leftover(app);
        let grab = if draws {
            Grab::Empty
        } else {
            self.grab_at(app, row, y, at)
        };
        if let Some(item) = grab.item() {
            if adds {
                match self.selection.iter().position(|&other| other == item) {
                    Some(place) => drop(self.selection.remove(place)),
                    None => self.selection.push(item),
                }
                self.selected_zoom = None;
                self.show(app);
                return;
            }
            if !self.affected().contains(&item) {
                self.select(app, vec![item]);
            }
        }
        self.press = Some(Press {
            grab,
            row,
            time: self.view.time_at(at),
            kept: if adds {
                self.selection.clone()
            } else {
                Vec::new()
            },
            has_moved: false,
            drop: None,
        });
    }

    /// Selects what is below the mouse, for the menu that opens there.
    pub fn press_right(&mut self, app: &App, row: i32, y: f32, at: f32) {
        self.release_leftover(app);
        match self.grab_at(app, row, y, at).item() {
            None => self.select(app, Vec::new()),
            Some(item) if !self.affected().contains(&item) => self.select(app, vec![item]),
            Some(_) => {}
        }
    }

    /// The mouse may have gone up where the window did not notice.
    fn release_leftover(&mut self, app: &App) {
        if self.press.as_ref().is_some_and(|press| press.has_moved) {
            self.release(app);
        }
        self.gesture_done();
    }

    pub fn drag(&mut self, app: &App, row: i32, at: f32) {
        let Some(mut press) = self.press.take() else {
            return;
        };
        let time = self.view.time_at(at);
        if !press.has_moved && press.grab != Grab::Empty {
            self.stop(app);
        }
        press.has_moved = true;
        match press.grab {
            Grab::Empty => self.draw_box(app, &press, row, time),
            Grab::Edge(item, is_end) => self.drag_edge(app, item, is_end, time - press.time),
            Grab::Fade(item, is_end) => self.drag_fade(app, item, is_end, time),
            Grab::Piece(_) => {
                let items = self.moved_items();
                if items.iter().any(|item| matches!(item, Item::Picture(_))) {
                    press.drop = self.lift(app, items, time, time - press.time);
                } else {
                    self.drag_sounds(app, &items, time - press.time);
                }
            }
        }
        self.press = Some(press);
    }

    fn draw_box(&mut self, app: &App, press: &Press, row: i32, time: i64) {
        let times = Span::between(press.time, time);
        let mut selection = press.kept.clone();
        let inside = pieces_in(self.edit(), (press.row, row), times);
        selection.extend(inside.into_iter().filter(|item| !press.kept.contains(item)));
        self.overlay.marked = Some(times);
        self.select(app, selection);
    }

    /// Everything that moves when a selected piece does.
    fn moved_items(&self) -> Vec<Item> {
        if self.is_linked {
            self.edit().with_linked(&self.selection)
        } else {
            self.selection.clone()
        }
    }

    /// Lets pictures float to another place. Nothing changes before the mouse
    /// goes up. Returns the place in the order, if it is a new one.
    fn lift(&mut self, app: &App, items: Vec<Item>, time: i64, by: i64) -> Option<usize> {
        let edit = self.edit();
        let is_moved = |id| items.contains(&Item::Picture(id));
        let rest: Vec<Span> = edit
            .placed()
            .filter(|(_, piece)| !is_moved(piece.id))
            .map(|(span, _)| span)
            .collect();
        let index = rest
            .iter()
            .filter(|span| (span.start + span.end) / 2 < time)
            .count();
        let mut moved = edit.clone();
        moved.move_pictures(&items, index, self.is_linked);
        let is_new = moved != *edit;
        let place = match rest.get(index) {
            Some(span) => span.start,
            None => rest.last().map_or(0, |span| span.end),
        };
        self.overlay = Overlay {
            shifted: items,
            by,
            are_lifted: true,
            drop: is_new.then_some(place),
            ..Overlay::default()
        };
        self.show(app);
        is_new.then_some(index)
    }

    fn drag_sounds(&mut self, app: &App, items: &[Item], by: i64) {
        let before = self.project.history.before_gesture();
        let edges: Vec<i64> = items
            .iter()
            .filter_map(|&item| before.span_of(item))
            .flat_map(|span| [span.start + by, span.end + by])
            .collect();
        let targets = self.targets(before, items);
        let snapped = self.magnet(app, edges, &targets);
        let by = by + snapped.map_or(0, |(distance, _)| distance);
        self.project
            .history
            .change_from_start(Gesture::Drag, |edit| edit.move_sounds(items, by));
        self.overlay.guide = snapped.map(|(_, target)| target);
        self.edit_changed(app);
    }

    fn drag_edge(&mut self, app: &App, item: Item, is_end: bool, by: i64) {
        let before = self.project.history.before_gesture();
        let Some(span) = before.span_of(item) else {
            return;
        };
        let old_edge = if is_end { span.end } else { span.start };
        let edge = old_edge + by;
        // Whatever meets this edge would hold it back.
        let mut targets = self.targets(before, &[item]);
        targets.retain(|target| (target - old_edge).abs() > SAME_EDGE);
        let snapped = self.magnet(app, [edge], &targets);
        let time = edge + snapped.map_or(0, |(distance, _)| distance);
        let old_source = self.source_start(before, item);
        let is_linked = self.is_linked;
        self.project
            .history
            .change_from_start(Gesture::Drag, |edit| {
                edit.trim(item, is_end, time, is_linked);
            });

        self.overlay = Overlay {
            guide: snapped.map(|(_, target)| target),
            ..Overlay::default()
        };
        let new_source = self.source_start(self.edit(), item);
        let has_moved_picture = matches!(item, Item::Picture(_)) || old_source != new_source;
        if let (false, Some(old), Some(new)) = (is_end, old_source, new_source) {
            // The gap closes when the mouse goes up. Until then the edge stays
            // below the mouse.
            self.overlay.by = new - old;
            self.overlay.shifted = self.following(item);
        }
        self.edit_changed(app);
        if has_moved_picture && let Some(span) = self.edit().span_of(item) {
            // Shows the first or the last picture that remains.
            let shown = if is_end {
                (span.end - self.info().frame_length()).max(span.start)
            } else {
                span.start
            };
            self.player.seek(shown);
        }
    }

    /// Where the picture of a piece starts in its clip.
    fn source_start(&self, edit: &ClipEdit, item: Item) -> Option<i64> {
        let is_picture = matches!(item, Item::Picture(_));
        let picture = edit
            .link_of(item)
            .filter(|_| is_picture || self.is_linked)?;
        Some(edit.picture(picture)?.source.start)
    }

    /// The picture of a piece and everything behind it.
    fn following(&self, item: Item) -> Vec<Item> {
        let edit = self.edit();
        let index_of = |item| edit.picture_index(edit.link_of(item)?);
        let first = index_of(item);
        let all = edit.items().into_iter().map(|(item, _)| item);
        all.filter(|&other| {
            (self.is_linked || matches!(other, Item::Picture(_))) && index_of(other) >= first
        })
        .collect()
    }

    fn drag_fade(&mut self, app: &App, item: Item, is_end: bool, time: i64) {
        let Some(span) = self.edit().span_of(item) else {
            return;
        };
        let wanted = if is_end {
            span.end - time
        } else {
            time - span.start
        };
        // Close to the edge there is no fade at all.
        let wanted = if wanted < self.pixels(app, FADE_WIDTH / 2.0) {
            0
        } else {
            wanted.min(span.length())
        };
        self.project.history.change_during(Gesture::Sounds, |edit| {
            edit.for_sounds(&[item], |piece| piece.set_fade(is_end, wanted));
        });
        self.edit_changed(app);
    }

    /// The mouse went up.
    pub fn release(&mut self, app: &App) {
        let Some(press) = self.press.take() else {
            return;
        };
        self.overlay = Overlay::default();
        if !press.has_moved {
            self.click(app, &press);
            return;
        }
        if let Some(index) = press.drop {
            let (items, is_linked) = (self.moved_items(), self.is_linked);
            self.project
                .history
                .change(|edit| edit.move_pictures(&items, index, is_linked));
        }
        self.gesture_done();
        self.edit_changed(app);
        if press.grab != Grab::Empty {
            // Trimming showed other pictures in the meantime.
            self.seek(app, self.position);
        }
    }

    fn click(&mut self, app: &App, press: &Press) {
        if press.kept.is_empty() {
            self.select(app, press.grab.item().into_iter().collect());
        }
        let targets = self.targets(self.edit(), &[]);
        let snapped = self.magnet(app, [press.time], &targets);
        self.seek(app, snapped.map_or(press.time, |(_, target)| target));
    }

    /// The start of something this long that is being moved, next to notable
    /// times. Also returns the time to which one of its ends jumped.
    pub fn snapped(&self, app: &App, at: f32, length: i64) -> (i64, Option<i64>) {
        let time = self.view.time_at(at);
        let targets = self.targets(self.edit(), &[]);
        match self.magnet(app, [time, time + length], &targets) {
            Some((distance, target)) => (time + distance, Some(target)),
            None => (time, None),
        }
    }

    fn magnet(
        &self,
        app: &App,
        edges: impl IntoIterator<Item = i64>,
        targets: &[i64],
    ) -> Option<(i64, i64)> {
        // Alt switches the magnet for as long as it is held.
        let is_exact = app.ui.global::<EditorState>().get_is_exact();
        if self.is_magnetic == is_exact {
            return None;
        }
        snap(edges, targets, self.pixels(app, SNAP_REACH))
    }

    /// The edges of all pieces but some, and the playhead.
    fn targets(&self, edit: &ClipEdit, without: &[Item]) -> Vec<i64> {
        let others = edit
            .items()
            .into_iter()
            .filter(|(item, _)| !without.contains(item));
        others
            .flat_map(|(_, span)| [span.start, span.end])
            .chain([0, self.position])
            .collect()
    }
}
