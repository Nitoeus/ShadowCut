use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::piece::{Item, PicturePiece, SoundPiece};
use crate::spans::Span;
use crate::zoom::Zooms;

/// Less than this is only a sliver, in microseconds.
pub(crate) const SHORTEST_PIECE: i64 = 50_000;
/// Louder than this mostly distorts.
pub const LOUDEST: f32 = 2.0;
/// Edges this close belong together.
const SAME_EDGE: i64 = 1_000;
/// Nobody hears a smaller step in loudness.
const SAME_LOUDNESS: f32 = 0.01;

/// One sound: its settings as a whole, and its pieces in order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TrackEdit {
    pub muted: bool,
    /// 1 leaves the sound as it is.
    pub volume: f32,
    /// They never overlap.
    pub pieces: Vec<SoundPiece>,
}

impl Default for TrackEdit {
    fn default() -> Self {
        Self {
            muted: false,
            volume: 1.0,
            pieces: Vec::new(),
        }
    }
}

impl TrackEdit {
    pub fn piece(&self, id: u32) -> Option<&SoundPiece> {
        self.pieces.iter().find(|piece| piece.id == id)
    }

    /// Whether a piece continues the one before it without any change, so the
    /// place between them must not be heard.
    pub(crate) fn is_seamless(&self, index: usize) -> bool {
        let Some(before) = index
            .checked_sub(1)
            .and_then(|index| self.pieces.get(index))
        else {
            return false;
        };
        self.pieces.get(index).is_some_and(|piece| {
            before.span().end == piece.start
                && before.source.end == piece.source.start
                && before.volume == piece.volume
                && (before.loudness(piece.start - 1) - piece.loudness(piece.start)).abs()
                    < SAME_LOUDNESS
        })
    }

    /// Whether anything of it is heard before `end`.
    pub(crate) fn is_heard(&self, end: i64) -> bool {
        let is_heard = |piece: &SoundPiece| piece.volume > 0.0 && piece.start < end;
        !self.muted && self.volume > 0.0 && self.pieces.iter().any(is_heard)
    }

    /// Puts the pieces in order. If two overlap, the earlier one ends sooner,
    /// because both then stay in step with their pictures.
    pub(crate) fn arrange(&mut self) {
        self.pieces.retain(|piece| !piece.source.is_empty());
        self.pieces.sort_by_key(|piece| piece.start);
        for index in 1..self.pieces.len() {
            let (before, after) = self.pieces.split_at_mut(index);
            let (before, piece) = (&mut before[index - 1], &mut after[0]);
            if before.span().end <= piece.start {
                continue;
            }
            if piece.start - before.start >= SHORTEST_PIECE {
                before.end_at(piece.start);
            } else {
                piece.start = before.span().end;
            }
        }
    }
}

/// Everything the user made of the footage. The files themselves stay the same.
///
/// Times are in microseconds, either on the timeline, which is the time in the
/// new clip, or in the footage.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ClipEdit {
    /// Where each clip is in the footage. No piece contains two of them.
    pub(crate) clips: Vec<Span>,
    pub(crate) pictures: Vec<PicturePiece>,
    pub tracks: Vec<TrackEdit>,
    /// The tracks in the order in which they are shown and written.
    pub order: Vec<usize>,
    next_id: u32,
}

impl ClipEdit {
    pub(crate) fn empty() -> Self {
        Self {
            clips: Vec::new(),
            pictures: Vec::new(),
            tracks: Vec::new(),
            order: Vec::new(),
            next_id: 0,
        }
    }

    pub(crate) fn new_id(&mut self) -> u32 {
        self.next_id += 1;
        self.next_id
    }

    pub fn pictures(&self) -> &[PicturePiece] {
        &self.pictures
    }

    /// The pictures with their places on the timeline.
    pub fn placed(&self) -> impl Iterator<Item = (Span, &PicturePiece)> {
        self.pictures.iter().scan(0, |start, piece| {
            let span = Span {
                start: *start,
                end: *start + piece.source.length(),
            };
            *start = span.end;
            Some((span, piece))
        })
    }

    /// The length of the new clip, which ends with its last picture.
    pub fn length(&self) -> i64 {
        self.pictures
            .iter()
            .map(|piece| piece.source.length())
            .sum()
    }

    /// Where the last piece of all ends.
    pub fn content_end(&self) -> i64 {
        let sounds = self.tracks.iter().filter_map(|track| track.pieces.last());
        sounds
            .map(|piece| piece.span().end)
            .fold(self.length(), i64::max)
    }

    pub fn picture(&self, id: u32) -> Option<&PicturePiece> {
        self.pictures.iter().find(|piece| piece.id == id)
    }

    /// Changes the zooms of a picture.
    pub fn zooms_mut(&mut self, id: u32) -> Option<&mut Zooms> {
        let piece = self.pictures.iter_mut().find(|piece| piece.id == id)?;
        Some(&mut piece.zooms)
    }

    /// The picture at a time of the timeline.
    pub fn picture_at(&self, time: i64) -> Option<(Span, &PicturePiece)> {
        self.placed().find(|(span, _)| span.contains(time))
    }

    /// The place of a picture among the others.
    pub fn picture_index(&self, id: u32) -> Option<usize> {
        self.pictures.iter().position(|piece| piece.id == id)
    }

    /// Where a piece is on the timeline.
    pub fn span_of(&self, item: Item) -> Option<Span> {
        match item {
            Item::Picture(id) => self
                .placed()
                .find(|(_, piece)| piece.id == id)
                .map(|(span, _)| span),
            Item::Sound(track, id) => Some(self.tracks.get(track)?.piece(id)?.span()),
        }
    }

    /// Every piece with its place on the timeline.
    pub fn items(&self) -> Vec<(Item, Span)> {
        let pictures = self
            .placed()
            .map(|(span, piece)| (Item::Picture(piece.id), span));
        let sounds = self.tracks.iter().enumerate().flat_map(|(track, edit)| {
            edit.pieces
                .iter()
                .map(move |piece| (Item::Sound(track, piece.id), piece.span()))
        });
        pictures.chain(sounds).collect()
    }

    /// The picture that a piece belongs to, or is.
    pub fn link_of(&self, item: Item) -> Option<u32> {
        match item {
            Item::Picture(id) => Some(id),
            Item::Sound(track, id) => Some(self.tracks.get(track)?.piece(id)?.link),
        }
        .filter(|&id| self.picture(id).is_some())
    }

    /// Adds everything that belongs to the same pictures.
    pub fn with_linked(&self, items: &[Item]) -> Vec<Item> {
        let links: HashSet<u32> = items
            .iter()
            .filter_map(|&item| self.link_of(item))
            .collect();
        let all = self.items().into_iter().map(|(item, _)| item);
        all.filter(|&item| {
            items.contains(&item) || self.link_of(item).is_some_and(|link| links.contains(&link))
        })
        .collect()
    }

    /// Whether a sound starts or ends together with its picture.
    pub(crate) fn has_edge_of_picture(&self, item: Item, is_end: bool) -> bool {
        let edge = |item| {
            let span = self.span_of(item)?;
            Some(if is_end { span.end } else { span.start })
        };
        let picture = self.link_of(item).map(Item::Picture);
        match (edge(item), picture.and_then(edge)) {
            (Some(own), Some(other)) => (own - other).abs() < SAME_EDGE,
            _ => false,
        }
    }

    /// The clip that a part of the footage comes from.
    pub(crate) fn clip_around(&self, source: Span) -> Span {
        let clip = self.clips.iter().find(|clip| clip.contains(source.start));
        clip.copied().unwrap_or(source)
    }

    /// The number of the clip that all pictures come from, if it is only one.
    pub(crate) fn only_clip(&self) -> Option<usize> {
        let clip_of = |piece: &PicturePiece| {
            self.clips
                .iter()
                .position(|clip| clip.contains(piece.source.start))
        };
        let first = clip_of(self.pictures.first()?)?;
        self.pictures
            .iter()
            .all(|piece| clip_of(piece) == Some(first))
            .then_some(first)
    }

    /// Whether a zoom changes a picture that is shown.
    pub(crate) fn has_visible_zoom(&self) -> bool {
        self.pictures.iter().any(|piece| {
            let mut zooms = piece.zooms.iter();
            zooms.any(|zoom| !zoom.span.within(piece.source).is_empty())
        })
    }

    /// Moves a track to another place in the order.
    pub fn move_track(&mut self, from: usize, to: usize) {
        if from < self.order.len() && to < self.order.len() {
            let track = self.order.remove(from);
            self.order.insert(to, track);
        }
    }

    /// The same edit with only one sound, which is heard even if it is muted.
    pub fn with_only(&self, sound: usize) -> Self {
        let mut edit = self.clone();
        for (index, track) in edit.tracks.iter_mut().enumerate() {
            track.muted = index != sound;
        }
        edit
    }

    /// Whether this belongs to these clips and makes sense. A saved edit may be
    /// damaged, or its clips may have changed.
    pub(crate) fn fits(&self, clips: &[Span], sounds: usize) -> bool {
        let is_inside = |source: Span| {
            let clip = self.clip_around(source);
            self.clips.contains(&clip)
                && !source.is_empty()
                && source.start >= clip.start
                && source.end <= clip.end
        };
        // Only empty sounds may be hidden.
        let mut shown = HashSet::new();
        let is_shown_once = self
            .order
            .iter()
            .all(|&sound| sound < self.tracks.len() && shown.insert(sound));
        let mut tracks = self.tracks.iter().enumerate();
        let are_all_shown =
            tracks.all(|(sound, track)| track.pieces.is_empty() || shown.contains(&sound));
        let mut ids = HashSet::new();
        clips.starts_with(&self.clips)
            && self.tracks.len() <= sounds
            && is_shown_once
            && are_all_shown
            && !self.pictures.is_empty()
            && self.pictures.iter().all(|piece| {
                ids.insert(piece.id)
                    && piece.id <= self.next_id
                    && is_inside(piece.source)
                    && piece.zooms.are_valid()
                    && piece.style.is_valid()
            })
            && self.tracks.iter().all(|track| {
                (0.0..=LOUDEST).contains(&track.volume)
                    && track.pieces.iter().all(|piece| {
                        ids.insert(piece.id)
                            && piece.id <= self.next_id
                            && piece.start >= 0
                            && is_inside(piece.source)
                            && (0.0..=LOUDEST).contains(&piece.volume)
                            && (0..=piece.fade_in).contains(&piece.fade_in_cut)
                            && (0..=piece.fade_out).contains(&piece.fade_out_cut)
                    })
                    && track
                        .pieces
                        .windows(2)
                        .all(|pair| pair[0].span().end <= pair[1].start)
            })
    }

    /// How far each picture was moved from its place in the footage.
    pub(crate) fn offsets(&self) -> HashMap<u32, i64> {
        self.placed()
            .map(|(span, piece)| (piece.id, span.start - piece.source.start))
            .collect()
    }

    /// Moves sounds as far as their pictures moved since `before`. What would
    /// be before the start of the timeline is left out.
    pub(crate) fn settle(
        &mut self,
        before: &HashMap<u32, i64>,
        follows: impl Fn(&SoundPiece) -> bool,
    ) {
        let after = self.offsets();
        for track in &mut self.tracks {
            for piece in &mut track.pieces {
                if let (Some(before), Some(after)) =
                    (before.get(&piece.link), after.get(&piece.link))
                    && follows(piece)
                {
                    piece.start += after - before;
                    if piece.start < 0 {
                        piece.cut_before(0);
                    }
                }
            }
            track.arrange();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::footage::testing::footage;

    #[test]
    fn places_pictures_one_after_another() {
        let edit = footage(&[(300, &["Game"]), (500, &["Game"])]).unchanged();
        let spans: Vec<_> = edit.placed().map(|(span, _)| span).collect();
        assert_eq!(
            spans,
            [
                Span { start: 0, end: 300 },
                Span {
                    start: 300,
                    end: 800
                }
            ]
        );
        assert_eq!((edit.length(), edit.content_end()), (800, 800));
        assert_eq!(edit.only_clip(), None);
        assert_eq!(edit.items().len(), 4);
    }

    #[test]
    fn finds_what_belongs_together() {
        let edit = footage(&[(300, &["Game", "Discord"]), (500, &["Game"])]).unchanged();
        let second = Item::Picture(edit.pictures[1].id);
        let game = Item::Sound(0, edit.tracks[0].pieces[1].id);
        assert_eq!(edit.with_linked(&[game]), [second, game]);
        assert_eq!(
            edit.with_linked(&[Item::Picture(edit.pictures[0].id)])
                .len(),
            3
        );
    }

    #[test]
    fn accepts_only_edits_of_the_same_clips() {
        let first = footage(&[(300, &["Game"]), (500, &[])]);
        let edit = first.unchanged();
        let fits = |edit: &ClipEdit, footage: &crate::Footage| {
            edit.fits(&footage.spans(), footage.info().sounds.len())
        };
        assert!(fits(&edit, &first));
        // Further clips may have been added and removed again.
        assert!(fits(
            &edit,
            &footage(&[(300, &["Game"]), (500, &[]), (9, &[])])
        ));
        assert!(!fits(&edit, &footage(&[(300, &["Game"]), (400, &[])])));
        assert!(!fits(&edit, &footage(&[(300, &[]), (500, &[])])));
        let mut damaged = edit.clone();
        damaged.pictures[0].source.end = 301;
        assert!(!fits(&damaged, &first));
        damaged = edit;
        damaged.pictures.clear();
        assert!(!fits(&damaged, &first));
    }

    #[test]
    fn moves_tracks() {
        let mut edit = footage(&[(9, &["a", "b", "c", "d"])]).unchanged();
        edit.move_track(3, 1);
        assert_eq!(edit.order, [0, 3, 1, 2]);
        edit.move_track(0, 3);
        assert_eq!(edit.order, [3, 1, 2, 0]);
        edit.move_track(1, 4);
        assert_eq!(edit.order, [3, 1, 2, 0]);
    }

    #[test]
    fn plays_one_sound_alone_even_if_muted() {
        let mut edit = footage(&[(9, &["a", "b", "c"])]).unchanged();
        edit.tracks[1].muted = true;
        let muted: Vec<_> = edit.with_only(1).tracks.iter().map(|t| t.muted).collect();
        assert_eq!(muted, [true, false, true]);
    }
}
