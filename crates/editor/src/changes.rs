//! Everything that can be done with the pieces of the timeline.
//!
//! `linked` means that sounds follow their pictures.

use std::collections::{HashMap, HashSet};

use crate::edit::{ClipEdit, SHORTEST_PIECE, TrackEdit};
use crate::piece::{Item, PicturePiece, SoundPiece};
use crate::spans::Span;
use crate::style::Style;
use crate::zoom::Zooms;

/// Copied pieces, with the places they had.
#[derive(Clone, Debug, Default)]
pub struct Excerpt {
    /// With the distance between the timeline and the footage.
    pictures: Vec<(i64, PicturePiece)>,
    /// With the number of the track.
    sounds: Vec<(usize, SoundPiece)>,
}

impl ClipEdit {
    /// Continues with a whole clip, which has a sound in each of `sounds`.
    pub(crate) fn append(&mut self, clip: Span, sounds: &[usize]) {
        let (id, start) = (self.new_id(), self.length());
        self.pictures.push(PicturePiece {
            id,
            source: clip,
            zooms: Zooms::default(),
            style: Style::default(),
        });
        for &sound in sounds {
            self.make_track(sound);
            let piece = SoundPiece::new(self.new_id(), id, start, clip);
            self.tracks[sound].pieces.push(piece);
            self.tracks[sound].arrange();
        }
    }

    /// Makes sure that a sound exists and is shown.
    pub(crate) fn make_track(&mut self, sound: usize) {
        while self.tracks.len() <= sound {
            self.order.push(self.tracks.len());
            self.tracks.push(TrackEdit::default());
        }
        if !self.order.contains(&sound) {
            self.order.push(sound);
        }
    }

    /// Divides these pieces at a time. Returns the new ones behind it.
    pub fn split(&mut self, items: &[Item], time: i64) -> Vec<Item> {
        let mut added = Vec::new();
        let mut links = HashMap::new();
        for &item in items {
            if let Item::Picture(id) = item
                && self.span_of(item).is_some_and(|s| is_divisible(s, time))
            {
                let new = self.new_id();
                self.split_picture(id, new, time);
                links.insert(id, new);
                added.push(Item::Picture(new));
            }
        }
        for &item in items {
            if let Item::Sound(track, id) = item
                && let Some(new) = self.split_sound(track, id, time)
            {
                added.push(Item::Sound(track, new));
            }
        }
        // What starts behind the cut belongs to the picture behind it.
        for piece in self.tracks.iter_mut().flat_map(|track| &mut track.pieces) {
            if let Some(&new) = links.get(&piece.link)
                && piece.start >= time
            {
                piece.link = new;
            }
        }
        added
    }

    fn split_picture(&mut self, id: u32, new: u32, time: i64) {
        let Some((index, start)) = self
            .placed()
            .enumerate()
            .find(|(_, (_, piece))| piece.id == id)
            .map(|(index, (span, _))| (index, span.start))
        else {
            return;
        };
        let piece = &mut self.pictures[index];
        let mut behind = piece.clone();
        behind.id = new;
        behind.source.start += time - start;
        piece.source.end = behind.source.start;
        let (before, after) = (piece.source.length(), behind.source.length());
        behind.style.shorten(before, 0);
        piece.style.shorten(0, after);
        self.pictures.insert(index + 1, behind);
    }

    /// Returns the piece behind the cut, if there is room for both.
    fn split_sound(&mut self, track: usize, id: u32, time: i64) -> Option<u32> {
        let span = self.span_of(Item::Sound(track, id))?;
        if !is_divisible(span, time) {
            return None;
        }
        let new = self.new_id();
        let track = self.tracks.get_mut(track)?;
        let piece = track.pieces.iter_mut().find(|piece| piece.id == id)?;
        let mut behind = piece.clone();
        behind.id = new;
        behind.cut_before(time);
        piece.cut_behind(time);
        track.pieces.push(behind);
        track.arrange();
        Some(new)
    }

    /// Removes these pieces. The pictures behind them close the gap.
    pub fn delete(&mut self, items: &[Item], linked: bool) {
        let before = self.offsets();
        self.retain(|item| !items.contains(&item));
        self.settle(&before, |_| linked);
    }

    /// Removes everything else.
    pub fn keep_only(&mut self, items: &[Item]) {
        let before = self.offsets();
        self.retain(|item| items.contains(&item));
        self.settle(&before, |_| true);
    }

    fn retain(&mut self, is_kept: impl Fn(Item) -> bool) {
        self.pictures
            .retain(|piece| is_kept(Item::Picture(piece.id)));
        for (track, edit) in self.tracks.iter_mut().enumerate() {
            edit.pieces
                .retain(|piece| is_kept(Item::Sound(track, piece.id)));
        }
    }

    /// Leaves only what is between two times of the timeline.
    pub fn keep_between(&mut self, kept: Span) {
        // Exact even next to a cut, or else pictures and sounds would move by
        // different distances.
        let places: Vec<_> = self.placed().map(|(span, _)| span).collect();
        for (piece, span) in self.pictures.iter_mut().zip(places) {
            let (part, offset) = (span.within(kept), piece.source.start - span.start);
            piece
                .style
                .shorten(part.start - span.start, span.end - part.end);
            piece.source = Span {
                start: part.start + offset,
                end: part.end + offset,
            };
        }
        self.pictures.retain(|piece| !piece.source.is_empty());
        for track in &mut self.tracks {
            track
                .pieces
                .retain(|piece| !piece.span().within(kept).is_empty());
            for piece in &mut track.pieces {
                let part = piece.span().within(kept);
                piece.cut_before(part.start);
                piece.cut_behind(part.end);
                piece.start -= kept.start;
            }
        }
    }

    /// Moves the start or the end of a piece to a time, as far as its clip goes.
    pub fn trim(&mut self, item: Item, is_end: bool, time: i64, linked: bool) {
        match item {
            Item::Picture(id) => self.trim_picture(id, is_end, time, linked),
            // Edges that belong together stay together.
            Item::Sound(..) if linked && self.has_edge_of_picture(item, is_end) => {
                if let Some(link) = self.link_of(item) {
                    self.trim_picture(link, is_end, time, true);
                }
            }
            Item::Sound(track, id) => self.trim_sound(track, id, is_end, time),
        }
    }

    fn trim_picture(&mut self, id: u32, is_end: bool, time: i64, linked: bool) {
        let Some(span) = self.span_of(Item::Picture(id)) else {
            return;
        };
        let followers: HashSet<u32> = self
            .items()
            .into_iter()
            .filter_map(|(item, _)| match item {
                Item::Sound(_, sound) if self.has_edge_of_picture(item, is_end) => Some(sound),
                _ => None,
            })
            .collect();
        let before = self.offsets();
        let Some(index) = self.picture_index(id) else {
            return;
        };
        let clip = self.clip_around(self.pictures[index].source);
        let source = &mut self.pictures[index].source;
        let wanted = source.start + time - span.start;
        let (old, new) = if is_end {
            let shortest = (source.start + SHORTEST_PIECE).min(source.end);
            let new = wanted.clamp(shortest, clip.end);
            (std::mem::replace(&mut source.end, new), new)
        } else {
            let latest = (source.end - SHORTEST_PIECE).max(source.start);
            let new = wanted.clamp(clip.start, latest);
            (std::mem::replace(&mut source.start, new), new)
        };
        if linked {
            // Still in the places from before, so the sounds only change where
            // the picture did.
            let edge = if is_end { span.end } else { span.start };
            for track in &mut self.tracks {
                for piece in track.pieces.iter_mut().filter(|piece| piece.link == id) {
                    let moves = followers.contains(&piece.id);
                    trim_along(piece, is_end, edge, edge + new - old, moves, clip);
                }
                track.pieces.retain(|piece| !piece.source.is_empty());
            }
        }
        self.settle(&before, |_| linked);
    }

    fn trim_sound(&mut self, track: usize, id: u32, is_end: bool, time: i64) {
        let Some(index) = self
            .tracks
            .get(track)
            .and_then(|track| track.pieces.iter().position(|piece| piece.id == id))
        else {
            return;
        };
        let pieces = &self.tracks[track].pieces;
        let (piece, span) = (&pieces[index], pieces[index].span());
        let clip = self.clip_around(piece.source);
        if is_end {
            let next = pieces.get(index + 1).map_or(i64::MAX, |next| next.start);
            let latest = next.min(piece.start + clip.end - piece.source.start);
            let time = time.clamp((span.start + SHORTEST_PIECE).min(latest), latest);
            self.tracks[track].pieces[index].end_at(time);
        } else {
            let previous = index
                .checked_sub(1)
                .map_or(0, |index| pieces[index].span().end);
            let earliest = previous.max(piece.start - (piece.source.start - clip.start));
            let time = time.clamp(earliest, (span.end - SHORTEST_PIECE).max(earliest));
            self.tracks[track].pieces[index].start_at(time);
        }
    }

    /// Moves pictures to another place in the order, counted without them. The
    /// sounds in `items` always go with their pictures.
    pub fn move_pictures(&mut self, items: &[Item], index: usize, linked: bool) {
        let before = self.offsets();
        let (moved, mut rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.pictures)
            .into_iter()
            .partition(|piece| items.contains(&Item::Picture(piece.id)));
        let index = index.min(rest.len());
        rest.splice(index..index, moved);
        self.pictures = rest;
        let chosen: HashSet<u32> = items
            .iter()
            .filter_map(|item| match item {
                Item::Sound(_, id) => Some(*id),
                Item::Picture(_) => None,
            })
            .collect();
        self.settle(&before, |piece| linked || chosen.contains(&piece.id));
    }

    /// Moves sounds by a distance, or to the nearest place that is free for all
    /// of them.
    pub fn move_sounds(&mut self, items: &[Item], distance: i64) {
        let (moved, others): (Vec<_>, Vec<_>) = self
            .items()
            .into_iter()
            .filter(|(item, _)| matches!(item, Item::Sound(..)))
            .partition(|(item, _)| items.contains(item));
        let obstacles: Vec<(Span, Span)> = moved
            .iter()
            .flat_map(|&(item, span)| {
                let same_track = others.iter().filter(move |(other, _)| {
                    matches!((item, other), (Item::Sound(a, _), Item::Sound(b, _)) if a == *b)
                });
                same_track.map(move |&(_, other)| (span, other))
            })
            .collect();
        let earliest = moved.iter().map(|(_, span)| -span.start).max().unwrap_or(0);
        let is_free = |distance: &i64| {
            *distance >= earliest
                && obstacles.iter().all(|(span, other)| {
                    span.end + distance <= other.start || span.start + distance >= other.end
                })
        };
        let beside = obstacles
            .iter()
            .flat_map(|(span, other)| [other.start - span.end, other.end - span.start]);
        let Some(distance) = beside
            .chain([distance, earliest, 0])
            .filter(is_free)
            .min_by_key(|free| (free - distance).abs())
        else {
            return;
        };
        self.for_sounds(items, |piece| piece.start += distance);
        self.link_lost_sounds();
        self.tracks.iter_mut().for_each(TrackEdit::arrange);
    }

    /// Changes how these pictures look.
    pub fn for_pictures(&mut self, ids: &[u32], mut change: impl FnMut(&mut PicturePiece)) {
        for piece in &mut self.pictures {
            if ids.contains(&piece.id) {
                change(piece);
            }
        }
    }

    /// Changes every sound among these pieces.
    pub fn for_sounds(&mut self, items: &[Item], mut change: impl FnMut(&mut SoundPiece)) {
        for (track, edit) in self.tracks.iter_mut().enumerate() {
            for piece in &mut edit.pieces {
                if items.contains(&Item::Sound(track, piece.id)) {
                    change(piece);
                }
            }
        }
    }

    /// Sounds that left their picture belong to the one they start with.
    fn link_lost_sounds(&mut self) {
        let pictures: Vec<_> = self
            .placed()
            .map(|(span, piece)| (piece.id, span))
            .collect();
        let pieces = self.tracks.iter_mut().flat_map(|track| &mut track.pieces);
        for piece in pieces.filter(|piece| !piece.is_free()) {
            let span = piece.span();
            let is_near =
                |(id, picture): &(u32, Span)| *id == piece.link && !picture.within(span).is_empty();
            if !pictures.iter().any(is_near)
                && let Some((id, _)) = pictures.iter().find(|(_, p)| p.contains(span.start))
            {
                piece.link = *id;
            }
        }
    }

    pub fn copy(&self, items: &[Item]) -> Excerpt {
        let pictures = self
            .placed()
            .filter(|(_, piece)| items.contains(&Item::Picture(piece.id)))
            .map(|(span, piece)| (span.start - piece.source.start, piece.clone()))
            .collect();
        let sounds = self.tracks.iter().enumerate().flat_map(|(track, edit)| {
            edit.pieces
                .iter()
                .filter(move |piece| items.contains(&Item::Sound(track, piece.id)))
                .map(move |piece| (track, piece.clone()))
        });
        Excerpt {
            pictures,
            sounds: sounds.collect(),
        }
    }

    /// Inserts copied pictures at a place in the order, with their sounds. Sounds
    /// without a picture start at `time`. Returns the new pieces.
    pub fn insert(
        &mut self,
        excerpt: &Excerpt,
        index: usize,
        time: i64,
        linked: bool,
    ) -> Vec<Item> {
        let mut before = self.offsets();
        let mut links = HashMap::new();
        let mut added = Vec::new();
        let index = index.min(self.pictures.len());
        for (place, (offset, piece)) in excerpt.pictures.iter().enumerate() {
            let id = self.new_id();
            links.insert(piece.id, id);
            before.insert(id, *offset);
            let piece = PicturePiece {
                id,
                ..piece.clone()
            };
            self.pictures.insert(index + place, piece);
            added.push(Item::Picture(id));
        }
        let (with_picture, alone): (Vec<_>, Vec<_>) = excerpt
            .sounds
            .iter()
            .filter(|(track, _)| *track < self.tracks.len())
            .partition(|(_, piece)| links.contains_key(&piece.link));
        let mut new = HashSet::new();
        for (track, piece) in with_picture {
            let id = self.new_id();
            new.insert(id);
            added.push(Item::Sound(*track, id));
            self.tracks[*track].pieces.push(SoundPiece {
                id,
                link: links[&piece.link],
                ..piece.clone()
            });
        }
        self.settle(&before, |piece| linked || new.contains(&piece.id));
        added.extend(self.insert_sounds(&alone, time));
        added
    }

    /// Inserts sounds that come without a picture.
    pub(crate) fn insert_sounds(
        &mut self,
        sounds: &[&(usize, SoundPiece)],
        time: i64,
    ) -> Vec<Item> {
        let Some(first) = sounds.iter().map(|(_, piece)| piece.start).min() else {
            return Vec::new();
        };
        // Behind everything there is always room. From there they move closer.
        let end = self.content_end();
        let mut added = Vec::new();
        for (track, piece) in sounds {
            let id = self.new_id();
            added.push(Item::Sound(*track, id));
            self.make_track(*track);
            self.tracks[*track].pieces.push(SoundPiece {
                id,
                start: piece.start - first + end,
                ..piece.clone()
            });
        }
        self.move_sounds(&added, time - end);
        added
    }

    /// Repeats these pieces right behind themselves.
    pub fn duplicate(&mut self, items: &[Item], linked: bool) -> Vec<Item> {
        let excerpt = self.copy(items);
        let last = self
            .pictures
            .iter()
            .rposition(|piece| items.contains(&Item::Picture(piece.id)));
        let end = items
            .iter()
            .filter_map(|&item| Some(self.span_of(item)?.end))
            .max();
        self.insert(
            &excerpt,
            last.map_or(0, |last| last + 1),
            end.unwrap_or(0),
            linked,
        )
    }
}

/// Whether there is room for a piece on both sides of a time.
fn is_divisible(span: Span, time: i64) -> bool {
    time - span.start >= SHORTEST_PIECE && span.end - time >= SHORTEST_PIECE
}

/// Changes a sound where its picture was changed. `from` and `to` are the edge
/// of the picture before and after.
fn trim_along(piece: &mut SoundPiece, is_end: bool, from: i64, to: i64, moves: bool, clip: Span) {
    let span = piece.span();
    if is_end {
        let latest = span.start + clip.end - piece.source.start;
        if moves || (span.end <= from && span.end > to) {
            piece.end_at(to.min(latest).max(span.start));
        }
    } else {
        let earliest = span.start - (piece.source.start - clip.start);
        if moves || (span.start >= from && span.start < to) {
            piece.start_at(to.max(earliest).min(span.end));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::footage::testing::footage;
    use crate::style::Fade;

    const SECOND: i64 = 1_000_000;

    fn seconds(start: i64, end: i64) -> Span {
        Span {
            start: start * SECOND,
            end: end * SECOND,
        }
    }

    /// Two clips of ten and six seconds with two sounds.
    fn edit() -> ClipEdit {
        let sounds: &[&str] = &["Game", "Voice"];
        footage(&[(10 * SECOND, sounds), (6 * SECOND, sounds)]).unchanged()
    }

    fn picture(edit: &ClipEdit, index: usize) -> Item {
        Item::Picture(edit.pictures[index].id)
    }

    fn sound(edit: &ClipEdit, track: usize, index: usize) -> Item {
        Item::Sound(track, edit.tracks[track].pieces[index].id)
    }

    fn sources(edit: &ClipEdit) -> Vec<Span> {
        edit.pictures.iter().map(|piece| piece.source).collect()
    }

    /// Where the pieces of a sound are, on the timeline and in the footage.
    fn sounds(edit: &ClipEdit, track: usize) -> Vec<(Span, Span)> {
        let pieces = edit.tracks[track].pieces.iter();
        pieces.map(|piece| (piece.span(), piece.source)).collect()
    }

    fn assert_in_step(edit: &ClipEdit) {
        let offsets = edit.offsets();
        for track in &edit.tracks {
            for piece in &track.pieces {
                assert_eq!(piece.start - piece.source.start, offsets[&piece.link]);
            }
        }
    }

    fn split_at(edit: &mut ClipEdit, second: i64) {
        let all: Vec<_> = edit.items().into_iter().map(|(item, _)| item).collect();
        edit.split(&all, second * SECOND);
    }

    #[test]
    fn closes_the_gap_after_deleting() {
        let mut edit = edit();
        split_at(&mut edit, 2);
        split_at(&mut edit, 5);
        let middle = edit.with_linked(&[picture(&edit, 1)]);
        assert_eq!(middle.len(), 3);
        edit.delete(&middle, true);
        assert_eq!(
            sources(&edit),
            [seconds(0, 2), seconds(5, 10), seconds(10, 16)]
        );
        assert_eq!(sounds(&edit, 1)[1], (seconds(2, 7), seconds(5, 10)));
        assert_in_step(&edit);
    }

    #[test]
    fn deletes_only_one_sound() {
        let mut edit = edit();
        split_at(&mut edit, 4);
        edit.delete(&[sound(&edit, 1, 0)], false);
        assert_eq!(edit.length(), 16 * SECOND);
        assert_eq!(edit.tracks[0].pieces.len(), 3);
        assert_eq!(sounds(&edit, 1)[0], (seconds(4, 10), seconds(4, 10)));
    }

    #[test]
    fn moves_pictures_with_their_sounds() {
        let mut edit = edit();
        split_at(&mut edit, 4);
        let first = edit.with_linked(&[picture(&edit, 0)]);
        edit.move_pictures(&first, 1, true);
        assert_eq!(
            sources(&edit),
            [seconds(4, 10), seconds(0, 4), seconds(10, 16)]
        );
        assert_eq!(sounds(&edit, 0)[1], (seconds(6, 10), seconds(0, 4)));
        assert_in_step(&edit);
        // Without the link only the picture moves.
        let sounds_before = sounds(&edit, 0);
        edit.move_pictures(&[picture(&edit, 0)], 9, false);
        assert_eq!(sounds(&edit, 0), sounds_before);
    }

    #[test]
    fn shortens_and_extends_again() {
        let mut edit = edit();
        let original = edit.clone();
        edit.trim(picture(&edit, 0), true, 7 * SECOND, true);
        assert_eq!(sounds(&edit, 0)[1], (seconds(7, 13), seconds(10, 16)));
        assert_in_step(&edit);
        // Not farther than the clip goes.
        edit.trim(picture(&edit, 0), true, 50 * SECOND, true);
        assert_eq!(edit, original);

        edit.trim(picture(&edit, 1), false, 12 * SECOND, true);
        assert_eq!(sources(&edit)[1], seconds(12, 16));
        assert_eq!(sounds(&edit, 1)[1], (seconds(10, 14), seconds(12, 16)));
        assert_in_step(&edit);
        edit.trim(picture(&edit, 1), false, -SECOND, true);
        assert_eq!(edit, original);
    }

    #[test]
    fn trims_a_sound_only_up_to_its_neighbors() {
        let mut edit = edit();
        split_at(&mut edit, 4);
        let (first, second) = (sound(&edit, 0, 0), sound(&edit, 0, 1));
        edit.trim(first, true, 3 * SECOND, false);
        edit.trim(second, false, 0, false);
        assert_eq!(sounds(&edit, 0)[1], (seconds(3, 10), seconds(3, 10)));
        // The picture stays, and so does the other sound.
        assert_eq!(edit.length(), 16 * SECOND);
        assert_eq!(sounds(&edit, 1)[0], (seconds(0, 4), seconds(0, 4)));
    }

    #[test]
    fn trims_the_picture_with_a_linked_sound() {
        let mut edit = edit();
        edit.trim(sound(&edit, 1, 0), true, 6 * SECOND, true);
        assert_eq!(edit.length(), 12 * SECOND);
        // An edge of its own does not belong to the picture anymore.
        edit.trim(sound(&edit, 1, 0), true, 5 * SECOND, false);
        edit.trim(sound(&edit, 1, 0), true, 4 * SECOND, true);
        assert_eq!(edit.length(), 12 * SECOND);
        // The picture takes only as much as it must from such a sound.
        edit.trim(picture(&edit, 0), true, 5 * SECOND, true);
        assert_eq!(sounds(&edit, 1)[0].0, seconds(0, 4));
        edit.trim(picture(&edit, 0), true, 3 * SECOND, true);
        assert_eq!(sounds(&edit, 1)[0].0, seconds(0, 3));
        assert_in_step(&edit);
    }

    #[test]
    fn moves_sounds_only_where_there_is_room() {
        let mut edit = edit();
        let voice = [sound(&edit, 1, 1)];
        edit.move_sounds(&voice, 3 * SECOND);
        assert_eq!(sounds(&edit, 1)[1].0, seconds(13, 19));
        assert_eq!(edit.content_end(), 19 * SECOND);
        assert_eq!(edit.length(), 16 * SECOND);
        edit.move_sounds(&voice, -5 * SECOND);
        assert_eq!(sounds(&edit, 1)[1].0, seconds(10, 16));
        // The other way there is more room behind the start.
        edit.trim(sound(&edit, 1, 0), false, 7 * SECOND, false);
        edit.move_sounds(&voice, -9 * SECOND);
        assert_eq!(sounds(&edit, 1)[0].0, seconds(1, 7));
        assert_eq!(edit.link_of(voice[0]), Some(edit.pictures[0].id));
    }

    #[test]
    fn repeats_and_inserts_pieces() {
        let mut edit = edit();
        split_at(&mut edit, 4);
        let first = edit.with_linked(&[picture(&edit, 0)]);
        let added = edit.duplicate(&first, true);
        assert_eq!(added.len(), 3);
        assert_eq!(
            sources(&edit),
            [
                seconds(0, 4),
                seconds(0, 4),
                seconds(4, 10),
                seconds(10, 16)
            ]
        );
        assert_in_step(&edit);

        let excerpt = edit.copy(&edit.with_linked(&[picture(&edit, 3)]));
        edit.insert(&excerpt, 0, 0, true);
        assert_eq!(sources(&edit)[0], seconds(10, 16));
        assert_in_step(&edit);
        assert!(edit.fits(&[seconds(0, 10), seconds(10, 16)], 2));
    }

    #[test]
    fn repeats_a_sound_alone() {
        let mut edit = edit();
        split_at(&mut edit, 4);
        edit.delete(&[sound(&edit, 0, 1), sound(&edit, 0, 2)], false);
        let added = edit.duplicate(&[sound(&edit, 0, 0)], true);
        assert_eq!(edit.span_of(added[0]), Some(seconds(4, 8)));
        assert_eq!(edit.length(), 16 * SECOND);
    }

    #[test]
    fn keeps_what_is_between_two_times() {
        let mut edit = edit();
        edit.keep_between(seconds(3, 12));
        assert_eq!(sources(&edit), [seconds(3, 10), seconds(10, 12)]);
        assert_eq!(sounds(&edit, 0)[1].0, seconds(7, 9));
        assert_in_step(&edit);
    }

    #[test]
    fn keeps_everything_in_step_right_behind_a_cut() {
        let mut edit = edit();
        split_at(&mut edit, 2);
        split_at(&mut edit, 5);
        edit.keep_between(Span {
            start: 2 * SECOND + 17_000,
            end: 5 * SECOND + 17_000,
        });
        assert_eq!(edit.length(), 3 * SECOND);
        assert_eq!(edit.tracks[0].pieces.len(), 2);
        assert_in_step(&edit);
    }

    #[test]
    fn keeps_a_sound_in_step_that_starts_before_its_picture() {
        let mut edit = edit();
        split_at(&mut edit, 2);
        edit.delete(&[sound(&edit, 0, 0)], false);
        edit.trim(sound(&edit, 0, 0), false, SECOND, false);
        // Without the first picture there is no room for what was before it.
        edit.delete(&[picture(&edit, 0), sound(&edit, 1, 0)], true);
        assert_eq!(sounds(&edit, 0)[0], (seconds(0, 8), seconds(2, 10)));
        assert_in_step(&edit);
    }

    #[test]
    fn changes_nothing_when_there_is_no_room_to_divide() {
        let mut edit = edit();
        let original = edit.clone();
        let all: Vec<_> = edit.items().into_iter().map(|(item, _)| item).collect();
        assert!(edit.split(&all, SHORTEST_PIECE / 2).is_empty());
        assert_eq!(edit, original);
    }

    #[test]
    fn divides_a_fade_without_changing_it() {
        let mut edit = edit();
        let item = sound(&edit, 0, 0);
        edit.for_sounds(&[item], |piece| {
            piece.set_fade(false, 4 * SECOND);
            piece.set_fade(true, 4 * SECOND);
        });
        let original = edit.tracks[0].pieces[0].clone();
        for time in [SECOND, 2 * SECOND, 5 * SECOND, 8 * SECOND] {
            split_at(&mut edit, time / SECOND);
        }
        let pieces = &edit.tracks[0].pieces;
        assert_eq!(pieces.len(), 6);
        for time in (0..10 * SECOND).step_by(250_000) {
            let piece = pieces.iter().find(|p| p.span().contains(time)).unwrap();
            let difference = piece.loudness(time) - original.loudness(time);
            assert!(difference.abs() < 1e-3, "{time}: {difference}");
        }
        assert!((1..5).all(|index| edit.tracks[0].is_seamless(index)));
        assert_eq!(pieces[1].heard_fades(), (SECOND, 0));
        assert_eq!(pieces[2].heard_fades(), (2 * SECOND, 0));
        assert!(edit.fits(&[seconds(0, 10), seconds(10, 16)], 2));
    }

    #[test]
    fn divides_the_fade_of_a_picture_without_changing_it() {
        let mut edit = edit();
        let id = edit.pictures[0].id;
        edit.for_pictures(&[id], |piece| {
            piece.style.fade_in = Fade::new(4 * SECOND);
            piece.style.fade_out = Fade::new(3 * SECOND);
        });
        let original = edit.pictures[0].clone();
        for second in [1, 2, 6, 9] {
            split_at(&mut edit, second);
        }
        let light = |piece: &PicturePiece, time| piece.style.look_at(piece.source, time).light;
        for time in (0..10 * SECOND).step_by(250_000) {
            let piece = edit.pictures.iter().find(|p| p.source.contains(time));
            let difference = light(piece.unwrap(), time) - light(&original, time);
            assert!(difference.abs() < 1e-3, "{time}: {difference}");
        }
        assert!(edit.pictures[5].style.is_plain());
        assert!(edit.fits(&[seconds(0, 10), seconds(10, 16)], 2));
    }

    #[test]
    fn links_sounds_to_the_right_half() {
        let mut edit = edit();
        // The voice was cut on its own before.
        edit.split(&[sound(&edit, 1, 0)], 6 * SECOND);
        split_at(&mut edit, 5);
        let group = edit.with_linked(&[picture(&edit, 1)]);
        // The picture, the game, and both parts of the voice behind the cut.
        assert_eq!(group.len(), 4);
        edit.delete(&group, true);
        assert_eq!(sounds(&edit, 1)[1], (seconds(5, 11), seconds(10, 16)));
    }
}
