//! Lays clips out next to each other, in lines that fit the window.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use slint::{Model, ModelRc, VecModel};

use crate::ui::{Clip, ClipLine};

/// The clips of the list. The window only builds the lines that it shows.
#[derive(Default)]
pub struct ClipGrid {
    lines: Rc<VecModel<ClipLine>>,
    clips: RefCell<Vec<Clip>>,
    /// Where each clip is in the list.
    places: RefCell<HashMap<i32, usize>>,
    columns: Cell<usize>,
}

impl ClipGrid {
    pub fn lines(&self) -> ModelRc<ClipLine> {
        ModelRc::from(Rc::clone(&self.lines))
    }

    pub fn show(&self, clips: Vec<Clip>) {
        let places = clips.iter().enumerate();
        let places = places.map(|(place, clip)| (clip.id, place)).collect();
        self.places.replace(places);
        self.clips.replace(clips);
        self.arrange();
    }

    /// Follows the width of the window.
    pub fn fit(&self, columns: usize) {
        if self.columns.replace(columns) != columns {
            self.arrange();
        }
    }

    pub fn columns(&self) -> usize {
        self.columns.get().max(1)
    }

    /// Changes one clip and leaves everything else alone.
    pub fn update(&self, id: i32, change: impl FnOnce(&mut Clip)) {
        let place = self.places.borrow().get(&id).copied();
        if let Some(place) = place {
            self.change(place, change);
        }
    }

    fn change(&self, place: usize, change: impl FnOnce(&mut Clip)) {
        let mut clips = self.clips.borrow_mut();
        change(&mut clips[place]);
        if let Some(line) = self.lines.row_data(place / self.columns()) {
            let column = place % self.columns();
            line.clips.set_row_data(column, clips[place].clone());
        }
    }

    /// The clips of the list, in this order.
    pub fn ids(&self) -> Vec<i32> {
        self.clips.borrow().iter().map(|clip| clip.id).collect()
    }

    /// Shows which clips are selected.
    pub fn mark(&self, is_selected: impl Fn(i32) -> bool) {
        let clips = self.clips.borrow();
        let states = clips.iter().enumerate();
        let changed: Vec<(usize, bool)> = states
            .map(|(place, clip)| (place, clip.selected, is_selected(clip.id)))
            .filter(|(_, old, new)| old != new)
            .map(|(place, _, new)| (place, new))
            .collect();
        drop(clips);
        for (place, is_selected) in changed {
            self.change(place, |clip| clip.selected = is_selected);
        }
    }

    fn arrange(&self) {
        let clips = self.clips.borrow();
        let views = clips.chunks(self.columns()).map(|line| ClipLine {
            has_heading: line.iter().any(|clip| !clip.heading.is_empty()),
            clips: ModelRc::from(Rc::new(VecModel::from(line.to_vec()))),
        });
        self.lines.set_vec(views.collect::<Vec<_>>());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip(id: i32) -> Clip {
        Clip {
            id,
            ..Clip::default()
        }
    }

    #[test]
    fn days_follow_each_other_in_the_same_line() {
        let grid = ClipGrid::default();
        let mut clips: Vec<Clip> = (0..8).map(clip).collect();
        for first in [0, 2] {
            clips[first].heading = "Today".into();
        }
        grid.fit(3);
        grid.show(clips);
        let lines: Vec<_> = grid
            .lines()
            .iter()
            .map(|line| (line.has_heading, line.clips.row_count()))
            .collect();
        assert_eq!(lines, [(true, 3), (false, 3), (false, 2)]);
    }

    #[test]
    fn a_picture_that_arrives_later_reaches_its_clip() {
        let grid = ClipGrid::default();
        // The numbers are places in another list.
        grid.show([7, 5, 3, 1, 0].map(clip).to_vec());
        grid.fit(2);
        assert_eq!(grid.lines().row_count(), 3);
        grid.update(1, |clip| clip.length = "0:30".into());
        grid.update(99, |clip| clip.length = "9:99".into());
        let line = grid.lines().row_data(1).unwrap();
        assert_eq!(line.clips.row_data(1).unwrap().length, "0:30");
        grid.mark(|id| id == 1);
        // Another width keeps what is known.
        grid.fit(5);
        let line = grid.lines().row_data(0).unwrap();
        let clip = line.clips.row_data(3).unwrap();
        assert_eq!((clip.length.as_str(), clip.selected), ("0:30", true));
        assert!(!line.clips.row_data(2).unwrap().selected);
        assert_eq!(grid.ids(), [7, 5, 3, 1, 0]);
    }
}
