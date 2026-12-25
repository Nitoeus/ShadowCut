use serde::{Deserialize, Serialize};

use crate::edit::ClipEdit;
use crate::footage::Footage;
use crate::piece::Item;
use crate::spans::Span;
use crate::zoom::Zooms;

/// An edit as it was saved, in the current form or in the one before.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
pub enum SavedEdit {
    Current(ClipEdit),
    Old(OldEdit),
}

/// The form in which the clip was one piece with parts left out.
#[derive(Serialize, Deserialize)]
pub struct OldEdit {
    length: i64,
    trim: Span,
    cuts: Vec<Span>,
    splits: Vec<i64>,
    joints: Vec<i64>,
    zooms: Zooms,
    tracks: Vec<OldTrack>,
    order: Vec<usize>,
}

#[derive(Serialize, Deserialize)]
struct OldTrack {
    muted: bool,
    volume: f32,
    cuts: Vec<Span>,
}

impl SavedEdit {
    /// Where the clips were in the footage, if that is known.
    pub fn places(&self) -> &[Span] {
        match self {
            Self::Current(edit) => &edit.clips,
            Self::Old(_) => &[],
        }
    }

    /// The edit, if it belongs to these clips.
    pub fn open(self, footage: &Footage) -> Option<ClipEdit> {
        let edit = match self {
            Self::Current(edit) => edit,
            Self::Old(edit) => edit.convert(footage)?,
        };
        let sounds = footage.info().sounds.len();
        edit.fits(&footage.spans(), sounds).then_some(edit)
    }
}

impl OldEdit {
    fn convert(self, footage: &Footage) -> Option<ClipEdit> {
        let clips = footage.spans();
        let starts = clips.iter().skip(1).map(|clip| clip.start);
        let mut edit = footage.unchanged();
        if self.length != footage.info().length
            || !starts.eq(self.joints)
            || self.tracks.len() != edit.tracks.len()
        {
            return None;
        }
        // Until something is removed, both forms count the same times.
        for (index, old) in self.tracks.into_iter().enumerate() {
            for cut in old.cuts {
                remove(
                    &mut edit,
                    cut,
                    |item| matches!(item, Item::Sound(track, _) if track == index),
                );
            }
            edit.tracks[index].muted = old.muted;
            edit.tracks[index].volume = old.volume;
        }
        edit.order = self.order;
        for piece in &mut edit.pictures {
            piece.zooms = self.zooms.clone();
        }
        for split in self.splits {
            split_all(&mut edit, split);
        }
        let mut cuts = self.cuts;
        cuts.push(Span {
            start: 0,
            end: self.trim.start,
        });
        cuts.push(Span {
            start: self.trim.end,
            end: self.length,
        });
        // From the end, so the times before stay the same.
        cuts.sort_by_key(|cut| std::cmp::Reverse(cut.start));
        for cut in cuts {
            remove(&mut edit, cut, |_| true);
        }
        Some(edit)
    }
}

fn split_all(edit: &mut ClipEdit, time: i64) {
    let all: Vec<_> = edit.items().into_iter().map(|(item, _)| item).collect();
    edit.split(&all, time);
}

/// Removes a part of the timeline from some pieces.
fn remove(edit: &mut ClipEdit, part: Span, is_affected: impl Fn(Item) -> bool) {
    if part.is_empty() {
        return;
    }
    for time in [part.start, part.end] {
        let items: Vec<_> = edit.items().into_iter().map(|(item, _)| item).collect();
        let items: Vec<_> = items
            .into_iter()
            .filter(|&item| is_affected(item))
            .collect();
        edit.split(&items, time);
    }
    let inside: Vec<_> = edit
        .items()
        .into_iter()
        .filter(|&(item, span)| is_affected(item) && part.contains((span.start + span.end) / 2))
        .map(|(item, _)| item)
        .collect();
    edit.delete(&inside, true);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::footage::testing::footage;

    #[test]
    fn opens_edits_of_the_older_form() {
        let text = r#"{
            "length": 16000000, "trim": {"start": 1000000, "end": 15000000},
            "cuts": [{"start": 4000000, "end": 6000000}],
            "splits": [8000000], "joints": [10000000],
            "zooms": [{"span": {"start": 2000000, "end": 3000000}, "x": 0.5, "y": 0.5, "factor": 2.0}],
            "tracks": [
                {"muted": false, "volume": 1.0, "cuts": []},
                {"muted": true, "volume": 0.5, "cuts": [{"start": 2000000, "end": 3000000}]}
            ],
            "order": [1, 0]
        }"#;
        let sounds: &[&str] = &["Game", "Voice"];
        let footage = footage(&[(10_000_000, sounds), (6_000_000, sounds)]);
        let saved: SavedEdit = serde_json::from_str(text).unwrap();
        let edit = saved.open(&footage).unwrap();
        let sources: Vec<_> = edit
            .pictures
            .iter()
            .map(|piece| (piece.source.start / 1000, piece.source.end / 1000))
            .collect();
        assert_eq!(
            sources,
            [(1000, 4000), (6000, 8000), (8000, 10_000), (10_000, 15_000)]
        );
        assert_eq!(edit.length(), 12_000_000);
        assert_eq!(
            (edit.tracks[0].pieces.len(), edit.tracks[1].pieces.len()),
            (4, 5)
        );
        assert!(edit.tracks[1].muted && edit.has_visible_zoom());
        assert_eq!(edit.order, [1, 0]);

        // The current form is read as itself.
        let text = serde_json::to_string(&edit).unwrap();
        let saved: SavedEdit = serde_json::from_str(&text).unwrap();
        assert_eq!(saved.open(&footage), Some(edit));
    }
}
