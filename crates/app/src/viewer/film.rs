//! The clip that is played.

use shadowcut_editor::{Footage, Player, Position, Span};
use slint::{ComponentHandle, Image, ModelRc, Rgb8Pixel, SharedPixelBuffer};

use super::hover::HoverPictures;
use super::in_film;
use crate::app::{App, clock};
use crate::editor;
use crate::editor::player_link::{self, PlayerView};
use crate::editor::view::exact_clock;
use crate::export_choices::{RATES, useless};
use crate::export_job;
use crate::preview_sound;
use crate::ui::{MarkView, ViewerState};

/// Used until the page knows its size.
const FIRST_SIZE: (u32, u32) = (640, 360);
/// Enough for a full screen without making pictures larger again.
const LARGEST_PICTURE: (u32, u32) = (2560, 1440);
/// The least that can be cut out.
const SHORTEST: i64 = 200_000;
/// With less than this left, playing starts over.
const ALMOST_NOTHING: i64 = 50_000;

/// All times are microseconds.
pub struct Film {
    pub id: u64,
    pub player: Player,
    pub footage: Footage,
    pub hover: HoverPictures,
    length: i64,
    /// What was marked during the recording.
    marks: Vec<i64>,
    /// The size of the pictures that the player makes.
    picture_size: (u32, u32),
    is_playing: bool,
    /// Playing continues once the mouse lets go of the time.
    resumes: bool,
    position: i64,
    /// What will be cut out, while that is being chosen.
    kept: Option<Span>,
}

impl Film {
    /// Starts to play.
    pub fn open(app: &App, id: u64, footage: Footage, mut marks: Vec<i64>) -> Self {
        let edit = footage.unchanged();
        let length = edit.length();
        marks.retain(|&mark| mark < length);
        let picture_size = picture_size(app, footage.info().size).unwrap_or(FIRST_SIZE);
        let player = player_link::start(footage.clone(), edit, picture_size, move |report| {
            in_film(id, move |app, film| report(app, film));
        });
        player.set_volume(preview_sound::gain(app));
        let state = app.ui.global::<ViewerState>();
        player.set_speed(state.get_speed());
        state.set_useless_rates(useless(&RATES, footage.info().fps));
        let mut film = Self {
            id,
            player,
            hover: HoverPictures::new(length),
            footage,
            length,
            marks,
            picture_size,
            is_playing: false,
            resumes: false,
            position: 0,
            kept: None,
        };
        film.show_marks(app);
        film.set_playing(app, true);
        film.show_position(app);
        film
    }

    pub fn fit(&mut self, app: &App) {
        if let Some(size) = picture_size(app, self.footage.info().size)
            && size != self.picture_size
        {
            self.picture_size = size;
            self.player.set_size(size);
        }
    }

    pub fn toggle_play(&mut self, app: &App) {
        self.set_playing(app, !self.is_playing);
    }

    fn set_playing(&mut self, app: &App, is_playing: bool) {
        if is_playing {
            // Only what will be cut out is of interest then.
            let is_outside =
                |kept: &Span| !(kept.start..kept.end - ALMOST_NOTHING).contains(&self.position);
            if let Some(kept) = self.kept.filter(is_outside) {
                self.seek(app, kept.start);
            }
            self.player.play();
        } else {
            self.player.pause();
        }
        self.show_playing(app, is_playing);
    }

    fn show_playing(&mut self, app: &App, is_playing: bool) {
        self.is_playing = is_playing;
        app.ui.global::<ViewerState>().set_is_playing(is_playing);
    }

    fn seek(&mut self, app: &App, time: i64) {
        self.position = time.clamp(0, self.length);
        self.player.seek(self.position);
        self.show_position(app);
    }

    pub fn jump(&mut self, app: &App, micros: i64) {
        self.seek(app, self.position + micros);
    }

    pub fn go_to_mark(&mut self, app: &App, index: usize) {
        if let Some(&mark) = self.marks.get(index) {
            self.seek(app, mark);
        }
    }

    /// Follows the mouse. The sound would only stutter meanwhile.
    pub fn scrub(&mut self, app: &App, at: f32) {
        if self.is_playing {
            self.resumes = true;
            self.set_playing(app, false);
        }
        self.seek(app, self.time_at(at));
    }

    pub fn scrub_done(&mut self, app: &App) {
        if std::mem::take(&mut self.resumes) {
            self.set_playing(app, true);
        }
    }

    /// The time at a place from 0 to 1.
    pub fn time_at(&self, at: f32) -> i64 {
        (f64::from(at.clamp(0.0, 1.0)) * self.length as f64) as i64
    }

    fn place_of(&self, time: i64) -> f32 {
        (time as f64 / self.length.max(1) as f64) as f32
    }

    pub fn kept(&self) -> Option<Span> {
        self.kept
    }

    /// Starts or ends choosing what to cut out.
    pub fn set_trimming(&mut self, app: &App, is_trimming: bool) {
        self.kept = is_trimming.then_some(Span {
            start: 0,
            end: self.length,
        });
        self.show_kept(app);
    }

    /// Moves one end of what will be cut out, and shows the picture there.
    pub fn trim(&mut self, app: &App, is_end: bool, at: f32) {
        self.trim_to(app, is_end, self.time_at(at));
        if let Some(kept) = self.kept {
            self.set_playing(app, false);
            // At the very end, there is no picture anymore.
            self.seek(app, if is_end { kept.end - 1 } else { kept.start });
        }
    }

    /// Cuts at the time that is shown.
    pub fn trim_here(&mut self, app: &App, is_end: bool) {
        if self.kept.is_none() {
            self.set_trimming(app, true);
        }
        self.trim_to(app, is_end, self.position);
    }

    fn trim_to(&mut self, app: &App, is_end: bool, time: i64) {
        if let Some(kept) = &mut self.kept {
            *kept = trimmed(*kept, is_end, time, self.length);
            self.show_kept(app);
        }
    }

    fn show_kept(&self, app: &App) {
        let state = app.ui.global::<ViewerState>();
        state.set_is_trimming(self.kept.is_some());
        if let Some(kept) = self.kept {
            let length = kept.end - kept.start;
            state.set_trim_start(self.place_of(kept.start));
            state.set_trim_end(self.place_of(kept.end));
            state.set_trim_length(exact_clock(length, 1).into());
            state.set_possible_sizes(export_job::possible(length));
        }
    }

    fn show_marks(&self, app: &App) {
        let marks = self.marks.iter().map(|&mark| MarkView {
            position: self.place_of(mark),
            label: exact_clock(mark, 1).into(),
        });
        let marks = marks.collect::<Vec<_>>();
        app.ui
            .global::<ViewerState>()
            .set_marks(ModelRc::from(marks.as_slice()));
    }

    fn show_position(&self, app: &App) {
        let state = app.ui.global::<ViewerState>();
        state.set_progress(self.place_of(self.position));
        let text = |micros: i64| clock(micros.unsigned_abs() / 1_000_000);
        state.set_time(text(self.position).into());
        state.set_total(text(self.length).into());
    }
}

impl PlayerView for Film {
    fn show_picture(&mut self, app: &App, picture: SharedPixelBuffer<Rgb8Pixel>) {
        app.ui
            .global::<ViewerState>()
            .set_picture(Image::from_rgb8(picture));
    }

    fn show_playback(&mut self, app: &App, position: Position) {
        // The last report may arrive after the user already stopped or went on.
        if !self.is_playing || !self.player.is_current(position) {
            return;
        }
        let position = position.time;
        self.position = position;
        match self.kept {
            Some(kept) if position >= kept.end => {
                self.set_playing(app, false);
                self.seek(app, kept.end);
            }
            _ => self.show_position(app),
        }
    }

    fn playback_ended(&mut self, app: &App) {
        self.show_playing(app, false);
    }

    fn player_failed(&mut self, app: &App, reason: &str) {
        self.show_playing(app, false);
        app.toasts.problem(app, "editor.play_failed", reason);
    }
}

/// Moves one end without passing the other one.
fn trimmed(kept: Span, is_end: bool, time: i64, length: i64) -> Span {
    if is_end {
        let earliest = (kept.start + SHORTEST).min(length);
        Span {
            end: time.clamp(earliest, length),
            ..kept
        }
    } else {
        let latest = (kept.end - SHORTEST).max(0);
        Span {
            start: time.clamp(0, latest),
            ..kept
        }
    }
}

/// The size of the pictures for the page, once that knows its own.
fn picture_size(app: &App, size: (u32, u32)) -> Option<(u32, u32)> {
    let state = app.ui.global::<ViewerState>();
    let scale = app.ui.window().scale_factor();
    let area = (
        state.get_picture_width() * scale,
        state.get_picture_height() * scale,
    );
    (area.0 > 0.0 && area.1 > 0.0).then(|| editor::fit(size, area, LARGEST_PICTURE))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ends_never_cross() {
        const LENGTH: i64 = 10_000_000;
        let ends = |kept: Span| (kept.start, kept.end);
        let all = Span {
            start: 0,
            end: LENGTH,
        };
        let kept = trimmed(all, false, 4_000_000, LENGTH);
        assert_eq!(ends(kept), (4_000_000, LENGTH));
        assert_eq!(
            ends(trimmed(kept, true, 1_000_000, LENGTH)),
            (4_000_000, 4_000_000 + SHORTEST)
        );
        assert_eq!(
            ends(trimmed(kept, false, 2 * LENGTH, LENGTH)),
            (LENGTH - SHORTEST, LENGTH)
        );
        // Clips that are shorter than the least length stay whole.
        let tiny = Span {
            start: 0,
            end: 50_000,
        };
        assert_eq!(ends(trimmed(tiny, true, 0, 50_000)), (0, 50_000));
        assert_eq!(ends(trimmed(tiny, false, 40_000, 50_000)), (0, 50_000));
    }
}
