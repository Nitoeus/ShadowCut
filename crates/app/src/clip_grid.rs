//! Lays clips out next to each other, in lines that fit the window.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use slint::{Model, ModelRc, VecModel};

use crate::ui::{Clip, ClipLine};

/// The clips of the list. The window only builds the lines that it shows.
#[derive(Default)]
pub struct ClipGrid {
    lines: Rc<VecModel<ClipLine>>,
    clips: RefCell<Vec<Clip>>,
    columns: Cell<usize>,
}

impl ClipGrid {
    pub fn lines(&self) -> ModelRc<ClipLine> {
        ModelRc::from(Rc::clone(&self.lines))
    }

    pub fn show(&self, clips: Vec<Clip>) {
        self.clips.replace(clips);
        self.arrange();
    }

    /// Follows the width of the window.
    pub fn fit(&self, columns: usize) {
        if self.columns.replace(columns) != columns {
            self.arrange();
        }
    }

    /// Changes one clip and leaves everything else alone.
    pub fn update(&self, id: i32, change: impl FnOnce(&mut Clip)) {
        let mut clips = self.clips.borrow_mut();
        let Some(clip) = clips.iter_mut().find(|clip| clip.id == id) else {
            return;
        };
        change(clip);
        for line in self.lines.iter() {
            if let Some(column) = line.clips.iter().position(|clip| clip.id == id) {
                line.clips.set_row_data(column, clip.clone());
                return;
            }
        }
    }

    /// The clips of the list, in this order.
    pub fn ids(&self) -> Vec<i32> {
        self.clips.borrow().iter().map(|clip| clip.id).collect()
    }

    /// Shows which clips are selected.
    pub fn mark(&self, is_selected: impl Fn(i32) -> bool) {
        let changed: Vec<_> = self
            .clips
            .borrow()
            .iter()
            .map(|clip| (clip.id, clip.selected, is_selected(clip.id)))
            .filter(|(_, old, new)| old != new)
            .collect();
        for (id, _, selected) in changed {
            self.update(id, |clip| clip.selected = selected);
        }
    }

    fn arrange(&self) {
        let clips = self.clips.borrow();
        let lines = split(&clips, self.columns.get().max(1), |clip| {
            !clip.heading.is_empty()
        });
        let views = lines.into_iter().map(|line| ClipLine {
            heading: line[0].heading.clone(),
            clips: ModelRc::from(Rc::new(VecModel::from(line.to_vec()))),
        });
        self.lines.set_vec(views.collect::<Vec<_>>());
    }
}

/// Starts a new line when one is full, and for everything that has a heading.
fn split<T>(items: &[T], columns: usize, has_heading: impl Fn(&T) -> bool) -> Vec<&[T]> {
    items
        .chunk_by(|_, next| !has_heading(next))
        .flat_map(|day| day.chunks(columns))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_day_starts_a_line() {
        // Capital letters stand for the first clip of a day.
        let lines = |clips: &str, columns| {
            let clips: Vec<char> = clips.chars().collect();
            split(&clips, columns, |clip| clip.is_uppercase())
                .into_iter()
                .map(String::from_iter)
                .collect::<Vec<_>>()
        };
        assert_eq!(lines("AbcdEfG", 3), ["Abc", "d", "Ef", "G"]);
        assert_eq!(lines("Ab", 1), ["A", "b"]);
        assert!(lines("", 3).is_empty());
    }

    #[test]
    fn a_picture_that_arrives_later_reaches_its_clip() {
        let grid = ClipGrid::default();
        let clip = |id| Clip {
            id,
            ..Clip::default()
        };
        grid.show((0..5).map(clip).collect());
        grid.fit(2);
        assert_eq!(grid.lines().row_count(), 3);
        grid.update(3, |clip| clip.length = "0:30".into());
        let line = grid.lines().row_data(1).unwrap();
        assert_eq!(line.clips.row_data(1).unwrap().length, "0:30");
        grid.mark(|id| id == 3);
        // Another width keeps what is known.
        grid.fit(5);
        let line = grid.lines().row_data(0).unwrap();
        let clip = line.clips.row_data(3).unwrap();
        assert_eq!((clip.length.as_str(), clip.selected), ("0:30", true));
        assert!(!line.clips.row_data(2).unwrap().selected);
        assert_eq!(grid.ids(), [0, 1, 2, 3, 4]);
    }
}
