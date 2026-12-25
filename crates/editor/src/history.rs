use crate::edit::{ClipEdit, SHORTEST_PIECE};

/// An edit whose steps can be undone.
#[derive(Clone, Debug)]
pub struct History {
    current: ClipEdit,
    undone: Vec<ClipEdit>,
    previous: Vec<ClipEdit>,
    /// Steps of the same gesture in a row are undone together.
    last_gesture: Option<Gesture>,
}

/// A change that arrives in many small steps, such as moving a slider.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gesture {
    /// Moving pieces or one of their edges.
    Drag,
    Volume(usize),
    /// The volume or a fade of the chosen pieces.
    Sounds,
    /// Moving or resizing a zoom.
    Zoom,
    /// Moving or enlarging a whole picture.
    Place,
    /// The colors or a fade of the chosen pictures.
    Look,
}

impl History {
    pub fn new(edit: ClipEdit) -> Self {
        Self {
            current: edit,
            undone: Vec::new(),
            previous: Vec::new(),
            last_gesture: None,
        }
    }

    pub fn current(&self) -> &ClipEdit {
        &self.current
    }

    /// The edit before the gesture that is going on.
    pub fn before_gesture(&self) -> &ClipEdit {
        match (self.last_gesture, self.previous.last()) {
            (Some(_), Some(edit)) => edit,
            _ => &self.current,
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.previous.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.undone.is_empty()
    }

    /// Applies a change, unless it would leave nothing of the clip.
    pub fn change(&mut self, change: impl FnOnce(&mut ClipEdit)) -> bool {
        self.apply(None, self.current.clone(), change)
    }

    /// Applies one of the many small steps of a gesture.
    pub fn change_during(&mut self, gesture: Gesture, change: impl FnOnce(&mut ClipEdit)) -> bool {
        self.apply(Some(gesture), self.current.clone(), change)
    }

    /// Like [`Self::change_during`], but each step starts again from the edit
    /// before the gesture. So nothing that was in the way gets lost.
    pub fn change_from_start(
        &mut self,
        gesture: Gesture,
        change: impl FnOnce(&mut ClipEdit),
    ) -> bool {
        let from = if self.last_gesture == Some(gesture) {
            self.before_gesture().clone()
        } else {
            self.current.clone()
        };
        self.apply(Some(gesture), from, change)
    }

    /// The next step of the same kind can be undone on its own.
    pub fn end_gesture(&mut self) {
        if self.last_gesture.take().is_some() && self.previous.last() == Some(&self.current) {
            self.previous.pop();
        }
    }

    pub fn undo(&mut self) -> bool {
        self.end_gesture();
        let Some(edit) = self.previous.pop() else {
            return false;
        };
        self.undone.push(std::mem::replace(&mut self.current, edit));
        true
    }

    pub fn redo(&mut self) -> bool {
        self.end_gesture();
        let Some(edit) = self.undone.pop() else {
            return false;
        };
        self.previous
            .push(std::mem::replace(&mut self.current, edit));
        true
    }

    fn apply(
        &mut self,
        gesture: Option<Gesture>,
        mut edit: ClipEdit,
        change: impl FnOnce(&mut ClipEdit),
    ) -> bool {
        change(&mut edit);
        if edit == self.current || edit.length() < SHORTEST_PIECE {
            return false;
        }
        if gesture.is_none() || gesture != self.last_gesture {
            self.end_gesture();
            let before = std::mem::replace(&mut self.current, edit);
            self.previous.push(before);
        } else {
            self.current = edit;
        }
        self.last_gesture = gesture;
        self.undone.clear();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::footage::testing::footage;
    use crate::piece::Item;

    const SECOND: i64 = 1_000_000;

    fn history() -> History {
        History::new(footage(&[(10 * SECOND, &["Game", "Voice"])]).unchanged())
    }

    #[test]
    fn undoes_and_repeats_steps() {
        let mut history = history();
        let original = history.current().clone();
        assert!(history.change(|edit| edit.tracks[0].muted = true));
        assert!(history.change(|edit| edit.move_track(0, 1)));
        assert!(!history.change(|_| {}));
        assert!(history.undo());
        assert!(history.current().order == [0, 1] && history.current().tracks[0].muted);
        assert!(history.redo());
        assert_eq!(history.current().order, [1, 0]);
        assert!(history.undo() && history.undo() && !history.undo());
        assert_eq!(history.current(), &original);
        assert!(history.change(|edit| edit.tracks[1].muted = true));
        assert!(!history.can_redo());
    }

    #[test]
    fn undoes_a_gesture_at_once() {
        let mut history = history();
        for volume in [0.9, 0.8, 0.7] {
            history.change_during(Gesture::Volume(0), |edit| edit.tracks[0].volume = volume);
        }
        history.end_gesture();
        history.change_during(Gesture::Volume(0), |edit| edit.tracks[0].volume = 0.1);
        assert!(history.undo());
        assert_eq!(history.current().tracks[0].volume, 0.7);
        assert!(history.undo());
        assert_eq!(history.current().tracks[0].volume, 1.0);
        assert!(!history.can_undo());
    }

    #[test]
    fn starts_every_step_from_the_same_edit() {
        let mut history = history();
        let original = history.current().clone();
        let item = Item::Picture(original.pictures()[0].id);
        for end in [6, 2, 8] {
            history.change_from_start(Gesture::Drag, |edit| {
                edit.trim(item, true, end * SECOND, true);
            });
            assert_eq!(history.current().length(), end * SECOND);
            assert_eq!(history.before_gesture(), &original);
        }
        // Back at the start, there is nothing to undo.
        history.change_from_start(Gesture::Drag, |edit| edit.trim(item, true, 0, true));
        history.change_from_start(Gesture::Drag, |edit| {
            edit.trim(item, true, 10 * SECOND, true)
        });
        history.end_gesture();
        assert!(!history.can_undo());
    }

    #[test]
    fn refuses_to_remove_everything() {
        let mut history = history();
        let item = Item::Picture(history.current().pictures()[0].id);
        assert!(!history.change(|edit| edit.delete(&[item], true)));
        assert!(!history.can_undo());
    }
}
