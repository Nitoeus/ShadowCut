use std::path::{Path, PathBuf};

use crate::clip::ClipInfo;
use crate::edit::ClipEdit;
use crate::error::{EditorError, Result};
use crate::music;
use crate::piece::Item;
use crate::spans::Span;

/// The clips that are cut together, one after another, and the music for them.
/// Everything else sees them as a single clip.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Footage {
    clips: Vec<PlacedClip>,
    info: ClipInfo,
}

/// One file of the footage.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PlacedClip {
    pub path: PathBuf,
    /// Where it starts in the footage, in microseconds.
    pub start: i64,
    pub length: i64,
    /// Which sound of the footage each of its own sounds belongs to.
    pub sounds: Vec<usize>,
    pub kind: Kind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Clip,
    /// It has one sound and no picture.
    Music,
    /// The file is gone. Its place stays, and is silent.
    MissingMusic,
}

/// A file that a saved edit needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedClip {
    pub path: PathBuf,
    pub is_music: bool,
    /// Whether the file is still the same.
    pub is_there: bool,
}

impl Footage {
    /// Reads the descriptions of all files. The first one decides the size of
    /// the picture.
    pub fn read(paths: &[PathBuf]) -> Result<Self> {
        let clips = paths
            .iter()
            .map(|path| Ok((path.clone(), ClipInfo::read(path)?)))
            .collect::<Result<Vec<_>>>()?;
        Self::join(clips).ok_or(EditorError::NoVideo)
    }

    /// Like [`Self::read`], for an edit that was saved with these places of the
    /// clips. Music that is gone leaves a silent place, so everything else is
    /// still there.
    pub fn reopen(clips: &[SavedClip], places: &[Span]) -> Result<Self> {
        let (first, others) = clips.split_first().ok_or(EditorError::NoVideo)?;
        let mut footage = Self::read(std::slice::from_ref(&first.path))?;
        for (index, clip) in others.iter().enumerate() {
            let place = places.get(index + 1).copied();
            if !clip.is_music {
                footage.push(clip.path.clone(), ClipInfo::read(&clip.path)?);
                continue;
            }
            let length = clip
                .is_there
                .then(|| music::length_of(&clip.path).ok().flatten())
                .flatten()
                .filter(|&length| place.is_none_or(|place| place.length() == length));
            match (length, place) {
                (Some(length), _) => drop(footage.push_music(&clip.path, length, Kind::Music)),
                (None, Some(place)) => {
                    footage.push_music(&clip.path, place.length(), Kind::MissingMusic);
                }
                (None, None) => return Err(EditorError::NoSound),
            }
        }
        Ok(footage)
    }

    fn join(clips: Vec<(PathBuf, ClipInfo)>) -> Option<Self> {
        let mut footage = Self {
            info: ClipInfo {
                length: 0,
                sounds: Vec::new(),
                ..clips.first()?.1.clone()
            },
            clips: Vec::new(),
        };
        for (path, info) in clips {
            footage.push(path, info);
        }
        Some(footage)
    }

    fn push(&mut self, path: PathBuf, clip: ClipInfo) {
        let music = self.music_sounds();
        self.clips.push(PlacedClip {
            path,
            start: self.info.length,
            length: clip.length,
            sounds: match_sounds(&mut self.info.sounds, clip.sounds, &music),
            kind: Kind::Clip,
        });
        self.info.length += clip.length;
        self.info.fps = self.info.fps.max(clip.fps);
    }

    /// Music always has a sound of its own. Returns the number of the clip.
    fn push_music(&mut self, path: &Path, length: i64, kind: Kind) -> usize {
        self.info.sounds.push(Some(music::name_of(path)));
        self.clips.push(PlacedClip {
            path: path.to_owned(),
            start: self.info.length,
            length,
            sounds: vec![self.info.sounds.len() - 1],
            kind,
        });
        self.info.length += length;
        self.clips.len() - 1
    }

    /// Makes another file available, unless it already is. Returns its number.
    pub fn add(&mut self, path: &Path) -> Result<usize> {
        let is_known = |clip: &PlacedClip| clip.path == path && clip.kind != Kind::MissingMusic;
        if let Some(known) = self.clips.iter().position(is_known) {
            return Ok(known);
        }
        let Some(length) = music::length_of(path)? else {
            self.push(path.to_owned(), ClipInfo::read(path)?);
            return Ok(self.clips.len() - 1);
        };
        // It was missing, and is back.
        let is_back = |clip: &PlacedClip| clip.path == path && clip.length == length;
        if let Some(known) = self.clips.iter().position(is_back) {
            self.clips[known].kind = Kind::Music;
            return Ok(known);
        }
        Ok(self.push_music(path, length, Kind::Music))
    }

    /// Uses a file: a clip continues behind everything else, and music starts at
    /// `time`. Returns the new pieces of music.
    pub fn place(&self, edit: &mut ClipEdit, clip: usize, time: i64) -> Vec<Item> {
        if !self.is_music(clip) {
            self.append_to(edit, clip);
            return Vec::new();
        }
        let span = self.describe_in(edit, clip);
        let added = edit.add_music(span, self.clips[clip].sounds[0], time);
        self.hide_unused(edit);
        added
    }

    /// Puts a whole clip behind everything else.
    pub(crate) fn append_to(&self, edit: &mut ClipEdit, clip: usize) {
        let span = self.describe_in(edit, clip);
        edit.append(span, &self.clips[clip].sounds);
        self.hide_unused(edit);
    }

    /// Tells an edit about all clips up to this one, and returns its place.
    fn describe_in(&self, edit: &mut ClipEdit, clip: usize) -> Span {
        let known = edit.clips.len().max(clip + 1);
        edit.clips = self.spans()[..known].to_vec();
        edit.clips[clip]
    }

    /// Music without any piece left disappears from the list of sounds.
    pub fn hide_unused(&self, edit: &mut ClipEdit) {
        edit.hide_empty(|sound| self.is_music_sound(sound));
    }

    /// Whether a file, by its number, only has sound.
    pub fn is_music(&self, clip: usize) -> bool {
        self.clips
            .get(clip)
            .is_some_and(|clip| clip.kind != Kind::Clip)
    }

    /// Whether a sound comes from music and not from a clip.
    pub fn is_music_sound(&self, sound: usize) -> bool {
        self.music_sounds().contains(&sound)
    }

    fn music_sounds(&self) -> Vec<usize> {
        let music = self.clips.iter().filter(|clip| clip.kind != Kind::Clip);
        music.flat_map(|clip| &clip.sounds).copied().collect()
    }

    /// Whether a file, by its number, is music that is gone.
    pub fn is_missing(&self, clip: usize) -> bool {
        let clip = self.clips.get(clip);
        clip.is_some_and(|clip| clip.kind == Kind::MissingMusic)
    }

    /// The names of music whose files are gone.
    pub fn missing(&self) -> Vec<String> {
        let clips = self.clips.iter();
        clips
            .filter(|clip| clip.kind == Kind::MissingMusic)
            .map(|clip| music::name_of(&clip.path))
            .collect()
    }

    /// The files that an edit needs to be opened again, and the edit without the
    /// others. Clips can only be left out at the end, because everything behind
    /// them would move.
    pub fn needed_for(&self, edit: &ClipEdit) -> (impl Iterator<Item = &Path>, ClipEdit) {
        let pictures = edit.pictures.iter().map(|piece| piece.source.start);
        let sounds = edit.tracks.iter().flat_map(|track| &track.pieces);
        let last = pictures
            .chain(sounds.map(|piece| piece.source.start))
            .max()
            .map_or(0, |time| self.clip_at(time));
        let clips = &self.clips[..=last];
        let sounds = clips.iter().flat_map(|clip| &clip.sounds).max();
        let sounds = sounds.map_or(0, |last| last + 1);
        let mut edit = edit.clone();
        edit.clips.truncate(clips.len());
        edit.tracks.truncate(sounds);
        edit.order.retain(|&sound| sound < sounds);
        (clips.iter().map(|clip| clip.path.as_path()), edit)
    }

    /// Where each clip is in the footage.
    pub fn spans(&self) -> Vec<Span> {
        let spans = self.clips.iter().map(|clip| Span {
            start: clip.start,
            end: clip.start + clip.length,
        });
        spans.collect()
    }

    /// The number of the clip at a time. The last one has no end.
    pub fn clip_at(&self, time: i64) -> usize {
        let after = self.clips.partition_point(|clip| clip.start <= time);
        after.saturating_sub(1)
    }

    /// The clip whose picture is shown at a time.
    pub(crate) fn video_at(&self, time: i64) -> usize {
        let is_shown = |clip: &PlacedClip| clip.kind == Kind::Clip && clip.start <= time;
        self.clips.iter().rposition(is_shown).unwrap_or(0)
    }

    /// Where the next clip with a picture starts.
    pub(crate) fn next_video(&self, clip: usize) -> Option<i64> {
        let mut later = self.clips.iter().skip(clip + 1);
        let next = later.find(|clip| clip.kind == Kind::Clip)?;
        Some(next.start)
    }

    /// Describes all clips together.
    pub fn info(&self) -> &ClipInfo {
        &self.info
    }

    /// The clip that everything started with.
    pub fn first_path(&self) -> &Path {
        &self.clips[0].path
    }

    pub fn paths(&self) -> impl Iterator<Item = &Path> {
        self.clips.iter().map(|clip| clip.path.as_path())
    }

    /// An edit that changes nothing yet.
    pub fn unchanged(&self) -> ClipEdit {
        let mut edit = ClipEdit::empty();
        for clip in 0..self.clips.len() {
            self.append_to(&mut edit, clip);
        }
        edit
    }

    /// An edit with nothing but the clip that everything started with.
    pub fn first_clip(&self) -> ClipEdit {
        let mut edit = ClipEdit::empty();
        self.append_to(&mut edit, 0);
        edit
    }

    pub(crate) fn clips(&self) -> &[PlacedClip] {
        &self.clips
    }
}

/// Continues each sound with the one of the same name, but no music. Others are
/// added.
fn match_sounds(
    known: &mut Vec<Option<String>>,
    new: Vec<Option<String>>,
    music: &[usize],
) -> Vec<usize> {
    let mut places = Vec::with_capacity(new.len());
    for name in new {
        // A clip may have several sounds of the same name, or without any.
        let place = (0..known.len())
            .find(|place| {
                known[*place] == name && !places.contains(place) && !music.contains(place)
            })
            .unwrap_or_else(|| {
                known.push(name);
                known.len() - 1
            });
        places.push(place);
    }
    places
}

#[cfg(test)]
pub(crate) mod testing {
    use super::*;

    /// Footage of clips with these lengths and names of sounds.
    pub fn footage(clips: &[(i64, &[&str])]) -> Footage {
        let clips = clips.iter().enumerate().map(|(index, &(length, sounds))| {
            let info = ClipInfo {
                length,
                size: (1920, 1080),
                fps: 60,
                sounds: sounds.iter().map(|name| Some((*name).to_owned())).collect(),
            };
            (PathBuf::from(format!("{index}.mp4")), info)
        });
        Footage::join(clips.collect()).unwrap()
    }

    impl Footage {
        pub fn add_song(&mut self, path: &Path, length: i64) -> usize {
            self.push_music(path, length, Kind::Music)
        }

        pub fn add_clip(&mut self, path: &Path, length: i64, sounds: &[&str]) -> usize {
            let clip = footage(&[(length, sounds)]).info;
            self.push(path.to_owned(), clip);
            self.clips.len() - 1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::footage;
    use crate::piece::Item;

    #[test]
    fn puts_clips_one_after_another() {
        let footage = footage(&[(10, &[]), (5, &[]), (20, &[])]);
        assert_eq!(footage.info().length, 35);
        for (time, clip) in [(-1, 0), (0, 0), (9, 0), (10, 1), (14, 1), (15, 2), (99, 2)] {
            assert_eq!(footage.clip_at(time), clip, "{time}");
        }
    }

    #[test]
    fn continues_sounds_of_the_same_name() {
        let footage = footage(&[
            (10, &["Game", "Discord"]),
            (10, &["Microphone", "Game"]),
            (10, &["Game", "Game"]),
        ]);
        let names: Vec<_> = footage.info().sounds.iter().flatten().collect();
        assert_eq!(names, ["Game", "Discord", "Microphone", "Game"]);
        let places: Vec<_> = footage.clips().iter().map(|c| c.sounds.clone()).collect();
        assert_eq!(places, [vec![0, 1], vec![2, 0], vec![0, 3]]);
    }

    #[test]
    fn leaves_out_clips_that_are_not_used_anymore() {
        let footage = footage(&[(300_000, &["Game"]), (500_000, &["Game", "Discord"])]);
        let mut edit = footage.unchanged();
        assert_eq!(footage.needed_for(&edit).0.count(), 2);
        assert_eq!(footage.needed_for(&edit).1, edit);
        let second = edit.with_linked(&[Item::Picture(edit.pictures()[1].id)]);
        edit.delete(&second, true);
        let (paths, needed) = footage.needed_for(&edit);
        assert_eq!(paths.count(), 1);
        assert_eq!(needed.order, [0]);
        assert!(needed.fits(&footage.spans()[..1], 1));
    }

    #[test]
    fn describes_all_clips_in_the_edit() {
        let footage = footage(&[(300_000, &["Game"]), (500_000, &["Game", "Discord"])]);
        let edit = footage.unchanged();
        assert_eq!(edit.length(), 800_000);
        assert_eq!((edit.tracks.len(), edit.order.len()), (2, 2));
        assert_eq!(edit.tracks[1].pieces[0].span().start, 300_000);
        assert!(edit.fits(&footage.spans(), 2));
    }
}
