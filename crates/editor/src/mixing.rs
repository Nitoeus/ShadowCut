use shadowcut_audio::CHANNELS;

use crate::edit::TrackEdit;
use crate::sound_source::frame_at;

const STEREO: usize = CHANNELS as usize;
/// Frames over which a sound fades at a cut, 5 ms, so it does not click.
const FADE: i64 = 240;

/// Whether a piece continues its neighbors, so it needs no fade there.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Edges {
    pub is_start_smooth: bool,
    pub is_end_smooth: bool,
}

/// Applies the changes to one sound. `samples` start with frame `first` of the
/// timeline and belong to the piece `index`.
pub(crate) fn apply(edit: &TrackEdit, index: usize, edges: Edges, first: i64, samples: &mut [f32]) {
    let piece = &edit.pieces[index];
    let volume = edit.volume * piece.volume;
    if edit.muted || volume <= 0.0 {
        samples.fill(0.0);
        return;
    }
    let span = piece.span();
    let (start, end) = (frame_at(span.start), frame_at(span.end));
    // The fade that was wanted, and the one that prevents a click.
    let fade = |wanted: i64, cut: i64, is_smooth: bool| {
        let (wanted, cut) = (frame_at(wanted).max(1) as f32, frame_at(cut));
        let shortest = if is_smooth { 1 } else { FADE } as f32;
        move |frames: i64| ((frames + cut) as f32 / wanted).min(frames as f32 / shortest)
    };
    let rising = fade(piece.fade_in, piece.fade_in_cut, edges.is_start_smooth);
    let falling = fade(piece.fade_out, piece.fade_out_cut, edges.is_end_smooth);
    for (at, frame) in (first..).zip(samples.as_chunks_mut::<STEREO>().0) {
        let gain = rising(at - start + 1).min(falling(end - at));
        let gain = volume * gain.clamp(0.0, 1.0);
        *frame = frame.map(|sample| sample * gain);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::piece::SoundPiece;
    use crate::spans::Span;

    const SECOND: i64 = 1_000_000;

    /// A sound with a single piece of one second.
    fn track() -> TrackEdit {
        let source = Span {
            start: 0,
            end: SECOND,
        };
        TrackEdit {
            pieces: vec![SoundPiece::new(1, 0, 0, source)],
            ..TrackEdit::default()
        }
    }

    /// The left channel of one second of constant sound after the changes.
    fn applied(edit: &TrackEdit, edges: Edges) -> Vec<f32> {
        let mut samples = vec![1.0; 48_000 * STEREO];
        apply(edit, 0, edges, 0, &mut samples);
        samples.into_iter().step_by(STEREO).collect()
    }

    #[test]
    fn fades_as_long_as_wanted() {
        let mut edit = track();
        edit.volume = 0.5;
        edit.pieces[0].fade_in = SECOND / 2;
        let result = applied(&edit, Edges::default());
        assert!((result[12_000] - 0.25).abs() < 1e-3);
        assert_eq!(result[36_000], 0.5);
        // Even without a fade of its own, no jump is larger than one step.
        let step = 0.5 / FADE as f32 + 1e-6;
        assert!(result.windows(2).all(|w| (w[1] - w[0]).abs() <= step));
        assert!(result[47_999] < 0.01);
    }

    #[test]
    fn changes_nothing_between_divided_pieces() {
        let smooth = Edges {
            is_start_smooth: true,
            is_end_smooth: true,
        };
        assert!(
            applied(&track(), smooth)
                .iter()
                .all(|&sample| sample == 1.0)
        );
    }

    #[test]
    fn gives_the_same_result_in_small_blocks() {
        let edit = track();
        let mut blocks = vec![1.0; 48_000 * STEREO];
        for (index, block) in blocks.chunks_mut(500 * STEREO).enumerate() {
            apply(&edit, 0, Edges::default(), index as i64 * 500, block);
        }
        let blocks: Vec<f32> = blocks.into_iter().step_by(STEREO).collect();
        assert_eq!(blocks, applied(&edit, Edges::default()));
    }

    #[test]
    fn silences_muted_sounds() {
        let mut edit = track();
        edit.muted = true;
        let is_silent = |edit: &TrackEdit| {
            let result = applied(edit, Edges::default());
            result.iter().all(|&sample| sample == 0.0)
        };
        assert!(is_silent(&edit));
        edit = track();
        edit.pieces[0].volume = 0.0;
        assert!(is_silent(&edit));
    }
}
