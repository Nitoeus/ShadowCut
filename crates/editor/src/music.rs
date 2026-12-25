//! Sounds from files without a picture, which stay where the user puts them.

use std::path::Path;

use shadowcut_media::MediaReader;

use crate::edit::{ClipEdit, SHORTEST_PIECE};
use crate::error::{EditorError, Result};
use crate::piece::{Item, SoundPiece};
use crate::spans::Span;

/// Music belongs to no picture. The numbers of pictures start at 1.
const NO_PICTURE: u32 = 0;

/// The length of a file with nothing but sound, or `None` if it has a video.
pub(crate) fn length_of(path: &Path) -> Result<Option<i64>> {
    let reader = MediaReader::open(path)?;
    if reader.video_track().is_some() {
        return Ok(None);
    }
    if reader.audio_tracks().is_empty() || reader.length() <= 0 {
        return Err(EditorError::NoSound);
    }
    Ok(Some(reader.length()))
}

/// What music is called: like its file.
pub(crate) fn name_of(path: &Path) -> String {
    let name = path.file_stem().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

impl SoundPiece {
    /// Whether it stays in its place, whatever happens to the pictures.
    pub fn is_free(&self) -> bool {
        self.link == NO_PICTURE
    }
}

impl ClipEdit {
    /// Whether a piece belongs to no picture.
    pub fn is_free(&self, item: Item) -> bool {
        let Item::Sound(track, id) = item else {
            return false;
        };
        let piece = self.tracks.get(track).and_then(|track| track.piece(id));
        piece.is_some_and(SoundPiece::is_free)
    }

    /// Plays a file from a time on, but not longer than the video. Without room
    /// behind that time, it starts at the beginning.
    pub(crate) fn add_music(&mut self, file: Span, sound: usize, time: i64) -> Vec<Item> {
        self.make_track(sound);
        let time = if self.length() - time < SHORTEST_PIECE {
            0
        } else {
            time
        };
        let source = Span {
            end: file.end.min(file.start + self.length() - time),
            ..file
        };
        let piece = SoundPiece::new(NO_PICTURE, NO_PICTURE, time, source);
        self.insert_sounds(&[&(sound, piece)], time)
    }

    /// Hides sounds that have no pieces anymore.
    pub(crate) fn hide_empty(&mut self, is_hidden: impl Fn(usize) -> bool) {
        let tracks = &self.tracks;
        self.order
            .retain(|&sound| !tracks[sound].pieces.is_empty() || !is_hidden(sound));
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use crate::edit::ClipEdit;
    use crate::footage::Footage;
    use crate::footage::testing::footage;
    use crate::piece::Item;
    use crate::spans::Span;

    const SECOND: i64 = 1_000_000;

    /// Two clips of ten seconds, with a song of a minute from second 3 on.
    fn with_music() -> (Footage, ClipEdit, Item) {
        let mut footage = footage(&[(10 * SECOND, &["Game"]), (10 * SECOND, &["Game"])]);
        let mut edit = footage.unchanged();
        let song = footage.add_song(Path::new("Song.mp3"), 60 * SECOND);
        let added = footage.place(&mut edit, song, 3 * SECOND);
        (footage, edit, added[0])
    }

    fn seconds(edit: &ClipEdit, item: Item) -> (i64, i64) {
        let span = edit.span_of(item).unwrap();
        (span.start / SECOND, span.end / SECOND)
    }

    #[test]
    fn music_ends_with_the_video() {
        let (footage, edit, music) = with_music();
        assert_eq!(edit.length(), 20 * SECOND);
        assert_eq!(seconds(&edit, music), (3, 20));
        assert_eq!(edit.tracks[1].pieces[0].source.start, 20 * SECOND);
        assert!(edit.is_free(music) && edit.link_of(music).is_none());
        assert!(edit.fits(&footage.spans(), 2));
    }

    #[test]
    fn music_starts_over_at_the_end_of_the_video() {
        let (footage, mut edit, music) = with_music();
        edit.delete(&[music], true);
        let added = footage.place(&mut edit, 2, 20 * SECOND);
        assert_eq!(seconds(&edit, added[0]), (0, 20));
    }

    #[test]
    fn music_stays_when_pictures_change() {
        let (_, mut edit, music) = with_music();
        let first = edit.with_linked(&[Item::Picture(edit.pictures()[0].id)]);
        assert_eq!(first.len(), 2);
        edit.delete(&first, true);
        assert_eq!(edit.length(), 10 * SECOND);
        assert_eq!(seconds(&edit, music), (3, 20));
        // Moving it does not make it follow a picture either.
        edit.move_sounds(&[music], -SECOND);
        assert_eq!(seconds(&edit, music), (2, 19));
        assert!(edit.is_free(music));
    }

    #[test]
    fn music_is_divided_and_shortened_on_its_own() {
        let (_, mut edit, music) = with_music();
        let behind = edit.split(&[music], 8 * SECOND);
        assert_eq!(edit.pictures().len(), 2);
        assert!(edit.is_free(behind[0]));
        edit.trim(music, true, 6 * SECOND, true);
        assert_eq!(seconds(&edit, music), (3, 6));
        assert_eq!(seconds(&edit, behind[0]), (8, 20));
        assert_eq!(edit.length(), 20 * SECOND);
    }

    #[test]
    fn empty_music_is_hidden_until_it_is_back() {
        let (footage, mut edit, music) = with_music();
        let copied = edit.copy(&[music]);
        edit.delete(&[music], true);
        footage.hide_unused(&mut edit);
        assert_eq!(edit.order, [0]);
        assert!(edit.fits(&footage.spans(), 2));
        edit.insert(&copied, 0, 0, true);
        assert_eq!(edit.order, [0, 1]);
    }

    #[test]
    fn unused_music_is_not_needed() {
        let (footage, mut edit, music) = with_music();
        assert_eq!(footage.needed_for(&edit).0.count(), 3);
        edit.delete(&[music], true);
        footage.hide_unused(&mut edit);
        let (paths, needed) = footage.needed_for(&edit);
        assert_eq!(paths.count(), 2);
        assert!(needed.fits(&footage.spans()[..2], 1));
    }

    #[test]
    fn clips_behind_music_keep_their_sounds_apart() {
        let (mut footage, mut edit, _) = with_music();
        let clip = footage.add_clip(Path::new("c.mp4"), 5 * SECOND, &["Song", "Game"]);
        footage.append_to(&mut edit, clip);
        // A sound with the name of the music is still another one.
        assert_eq!(footage.clips()[clip].sounds, [2, 0]);
        assert_eq!(edit.length(), 25 * SECOND);
        assert!(footage.is_music_sound(1) && !footage.is_music_sound(2));
        assert_eq!(footage.video_at(30 * SECOND), 1);
        assert_eq!(footage.video_at(81 * SECOND), clip);
        assert_eq!(footage.clip_at(30 * SECOND), 2);
        let last = edit.pictures()[2].source;
        assert_eq!(last, Span::between(80 * SECOND, 85 * SECOND));
    }
}
