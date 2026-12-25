//! Finds pieces of the timeline by row and time.

use shadowcut_editor::{ClipEdit, Item, Span};

/// A row of the timeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    Picture,
    Sound(usize),
}

impl Row {
    /// The window counts the rows from the top, where the sounds may have
    /// another order than in the file.
    pub fn from_number(number: i32, order: &[usize]) -> Option<Self> {
        if number == 0 {
            return Some(Self::Picture);
        }
        let place = usize::try_from(number - 1).ok()?;
        order.get(place).copied().map(Self::Sound)
    }

    fn contains(self, item: Item) -> bool {
        match (self, item) {
            (Self::Picture, Item::Picture(_)) => true,
            (Self::Sound(row), Item::Sound(track, _)) => row == track,
            _ => false,
        }
    }
}

/// The piece of a row at a time.
pub fn piece_at(edit: &ClipEdit, row: Row, time: i64) -> Option<(Item, Span)> {
    edit.items()
        .into_iter()
        .find(|&(item, span)| row.contains(item) && span.contains(time))
}

/// All pieces that a box touches, from one row to another.
pub fn pieces_in(edit: &ClipEdit, rows: (i32, i32), times: Span) -> Vec<Item> {
    let rows: Vec<Row> = (rows.0.min(rows.1)..=rows.0.max(rows.1))
        .filter_map(|number| Row::from_number(number, &edit.order))
        .collect();
    edit.items()
        .into_iter()
        .filter(|&(item, span)| {
            span.start < times.end
                && span.end > times.start
                && rows.iter().any(|row| row.contains(item))
        })
        .map(|(item, _)| item)
        .collect()
}

/// How far to move so that one of `edges` meets a target nearby, and where.
pub fn snap(
    edges: impl IntoIterator<Item = i64>,
    targets: &[i64],
    reach: i64,
) -> Option<(i64, i64)> {
    edges
        .into_iter()
        .flat_map(|edge| targets.iter().map(move |&target| (target - edge, target)))
        .min_by_key(|(distance, _)| distance.abs())
        .filter(|(distance, _)| distance.abs() <= reach)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_rows_like_the_window() {
        let order = [2, 0, 1];
        assert_eq!(Row::from_number(0, &order), Some(Row::Picture));
        assert_eq!(Row::from_number(1, &order), Some(Row::Sound(2)));
        assert_eq!(Row::from_number(4, &order), None);
        assert_eq!(Row::from_number(-1, &order), None);
    }

    #[test]
    fn snaps_only_to_near_times() {
        assert_eq!(snap([103], &[0, 100, 110], 5), Some((-3, 100)));
        assert_eq!(snap([120], &[0, 100, 110], 5), None);
        assert_eq!(snap([7], &[], 5), None);
        // The end of a piece is nearer than its start.
        assert_eq!(snap([46, 99], &[50, 100], 5), Some((1, 100)));
    }
}
