use crate::edit::ClipEdit;
use crate::error::Result;
use crate::footage::Footage;
use crate::mixing::{Edges, apply};
use crate::sound_source::{SoundSource, frame_at};

/// The sounds of the new clip, with every change applied.
pub(crate) struct SoundProgram {
    footage: Footage,
    /// One is enough while all sounds are in step. Sounds that were moved need
    /// one of their own, because they are read from other places.
    readers: Vec<Reader>,
    /// The next frame on the timeline.
    position: i64,
    tracks: Vec<Vec<f32>>,
}

struct Reader {
    source: SoundSource,
    /// Where the next block continues without searching.
    next: i64,
    samples: Vec<Vec<f32>>,
}

impl SoundProgram {
    pub fn new(footage: &Footage) -> Result<Self> {
        Ok(Self {
            readers: vec![Reader::open(footage)?],
            footage: footage.clone(),
            position: 0,
            tracks: Vec::new(),
        })
    }

    /// Continues at a time of the timeline, in microseconds.
    pub fn restart(&mut self, time: i64) {
        self.position = frame_at(time);
    }

    /// The next frame on the timeline.
    pub fn position(&self) -> i64 {
        self.position
    }

    /// Produces up to `most` frames of every sound, and none at the end.
    pub fn read(&mut self, edit: &ClipEdit, most: usize) -> Result<&[Vec<f32>]> {
        self.tracks.resize(edit.tracks.len(), Vec::new());
        let end = frame_at(edit.length());
        if self.position >= end {
            self.tracks.iter_mut().for_each(Vec::clear);
            return Ok(&self.tracks);
        }
        // Until the next change every sound is a single piece, or silent.
        let changes = edit.tracks.iter().flat_map(|track| {
            let spans = track.pieces.iter().map(|piece| piece.span());
            spans.flat_map(|span| [frame_at(span.start), frame_at(span.end)])
        });
        let change = changes
            .filter(|&frame| frame > self.position)
            .fold(end, i64::min);
        let frames = most.min((change - self.position) as usize);

        let playing: Vec<_> = edit
            .tracks
            .iter()
            .enumerate()
            .filter_map(|(track, edit)| {
                let index = edit.pieces.iter().position(|piece| {
                    let span = piece.span();
                    (frame_at(span.start)..frame_at(span.end)).contains(&self.position)
                })?;
                let piece = &edit.pieces[index];
                // The distance is rounded once, so divided pieces stay exact.
                let source = self.position + frame_at(piece.source.start - piece.start);
                Some((track, index, source))
            })
            .collect();
        for track in &mut self.tracks {
            track.clear();
            track.resize(frames * SoundSource::CHANNELS, 0.0);
        }
        let mut sources: Vec<i64> = playing.iter().map(|&(_, _, source)| source).collect();
        sources.sort_unstable();
        sources.dedup();
        for (reader, source) in self.assign_readers(&sources)? {
            let reader = &mut self.readers[reader];
            reader.read(source, frames)?;
            for &(track, index, _) in playing.iter().filter(|playing| playing.2 == source) {
                std::mem::swap(&mut self.tracks[track], &mut reader.samples[track]);
                let edit = &edit.tracks[track];
                let edges = Edges {
                    is_start_smooth: edit.is_seamless(index),
                    is_end_smooth: edit.is_seamless(index + 1),
                };
                apply(edit, index, edges, self.position, &mut self.tracks[track]);
            }
        }
        self.position += frames as i64;
        Ok(&self.tracks)
    }

    /// Chooses a reader for each place in the footage, if possible the one that
    /// is already there.
    fn assign_readers(&mut self, sources: &[i64]) -> Result<Vec<(usize, i64)>> {
        while self.readers.len() < sources.len() {
            self.readers.push(Reader::open(&self.footage)?);
        }
        let mut free: Vec<usize> = (0..self.readers.len()).collect();
        let mut assigned = Vec::new();
        let mut waiting = Vec::new();
        for &source in sources {
            let near = free.iter().position(|&r| self.readers[r].next == source);
            match near {
                Some(place) => assigned.push((free.remove(place), source)),
                None => waiting.push(source),
            }
        }
        assigned.extend(free.into_iter().zip(waiting));
        Ok(assigned)
    }
}

impl Reader {
    fn open(footage: &Footage) -> Result<Self> {
        let source = SoundSource::open(footage)?;
        Ok(Self {
            samples: vec![Vec::new(); source.track_count()],
            source,
            next: 0,
        })
    }

    fn read(&mut self, start: i64, frames: usize) -> Result<()> {
        self.source.read(start, frames, &mut self.samples)?;
        self.next = start + frames as i64;
        Ok(())
    }
}
