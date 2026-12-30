use std::time::Duration;

use shadowcut_config::PICTURE;
use shadowcut_editor::{
    ClipEdit, ClipInfo, Estimator, Excerpt, Footage, Gesture, Item, Peaks, Player, Position, Span,
    save_still,
};
use shadowcut_platform::new_picture;
use slint::{ComponentHandle, Image, Rgb8Pixel, SharedPixelBuffer, Timer, TimerMode};

use super::current_piece::CurrentPiece;
use super::loading::{self, Requests};
use super::marks;
use super::pieces::rounded_volume;
use super::player_link::PlayerView;
use super::pointer::{Overlay, Press};
use super::project::{DraftState, Project};
use super::settings::stop_typing;
use super::timeline::{Scene, Timeline};
use super::view::View;
use super::zooms::ChosenZoom;
use super::{export_panel, in_session, next_id, player_link, with_session};
use crate::app::App;
use crate::app_colors;
use crate::clip_bin;
use crate::clips_page;
use crate::drafts::{Draft, DraftStore};
use crate::preview_sound;
use crate::sound_look::SoundLook;
use crate::ui::{EditorState, MenuKind, OpenMenu, SoundKind};

/// Resizing and zooming arrive in many small steps. Everything that takes a
/// while only follows once they pause.
const PAUSE: Duration = Duration::from_millis(150);
/// Used until the page knows its size.
const FIRST_SIZE: (u32, u32) = (640, 360);
/// More pixels would cost power without looking much better.
const LARGEST_PREVIEW: (u32, u32) = (1920, 1080);
const LONG_STEP: i64 = 1_000_000;
/// Repeating less than this would only make noise.
const SHORTEST_LOOP: i64 = 100_000;
/// The draft is written once no change followed for this long.
const DRAFT_DELAY: Duration = Duration::from_millis(700);

/// One or more clips that are being cut. All times are those of the timeline,
/// which is also the time in the new clip.
pub struct Session {
    id: u64,
    pub(super) project: Project,
    pub(super) player: Player,
    /// The size of the pictures that the player makes.
    preview_size: (u32, u32),
    pub(super) is_playing: bool,
    /// Playing continues once the mouse lets go of the time.
    resumes: bool,
    /// The time that is shown.
    pub(super) position: i64,
    pub(super) view: View,
    pub(super) selection: Vec<Item>,
    /// Then nothing else is selected.
    pub(super) selected_zoom: Option<ChosenZoom>,
    pub(super) current: CurrentPiece,
    pub(super) press: Option<Press>,
    pub(super) overlay: Overlay,
    pub(super) copied: Option<Excerpt>,
    /// Sounds follow their pictures.
    pub(super) is_linked: bool,
    /// Edges jump to others nearby.
    pub(super) is_magnetic: bool,
    /// The only sound that is heard for now. The result has all of them.
    solo: Option<usize>,
    /// Plays the selection again and again.
    is_looping: bool,
    looks: Vec<SoundLook>,
    /// What the clips of the footage are called.
    names: Vec<String>,
    /// What was marked during the recordings, as times in the footage.
    marks: Vec<i64>,
    peaks: Vec<Peaks>,
    pub(super) timeline: Timeline,
    pause: Timer,
    draft_pause: Timer,
    size_pause: Timer,
    waveforms: Requests,
    thumbnails: Requests,
    /// Nothing until the footage was read.
    pub(super) estimator: Option<Estimator>,
}

impl Session {
    pub fn open(app: &App, project: Project) -> Self {
        let id = next_id(app);
        let (footage, edit) = (&project.footage, project.history.current());
        let state = app.ui.global::<EditorState>();
        state.set_picture(Image::default());
        app.ui.global::<OpenMenu>().set_kind(MenuKind::None);
        let mut session = Self {
            id,
            player: start_player(app, id, footage.clone(), edit.clone()),
            preview_size: FIRST_SIZE,
            is_playing: false,
            resumes: false,
            position: 0,
            view: View::new(edit.content_end()),
            selection: Vec::new(),
            selected_zoom: None,
            current: CurrentPiece::default(),
            press: None,
            overlay: Overlay::default(),
            copied: None,
            is_linked: true,
            is_magnetic: true,
            solo: None,
            is_looping: false,
            looks: Vec::new(),
            names: Vec::new(),
            marks: Vec::new(),
            peaks: Vec::new(),
            timeline: Timeline::new(app),
            project,
            pause: Timer::default(),
            draft_pause: Timer::default(),
            size_pause: Timer::default(),
            waveforms: Requests::default(),
            thumbnails: Requests::default(),
            estimator: None,
        };
        session.set_playing(app, false);
        session.footage_changed(app);
        session
    }

    /// Reads what the timeline shows of the footage.
    fn footage_changed(&mut self, app: &App) {
        self.looks = self.read_looks(app);
        self.peaks.resize(self.looks.len(), Peaks::default());
        let paths = self.project.footage.paths();
        self.names = paths
            .map(|path| clips_page::title_of_path(app, path))
            .collect();
        self.marks = marks::read(&self.project.footage);
        app_colors::learn(app, self.app_names());
        loading::waveforms(self.id, self.footage().clone(), &self.waveforms);
        export_panel::read_footage(app, self);
        self.view_changed(app);
    }

    fn read_looks(&self, app: &App) -> Vec<SoundLook> {
        let mut looks = SoundLook::of_all(&self.info().sounds, &app.colors.get());
        for (sound, look) in looks.iter_mut().enumerate() {
            if self.footage().is_music_sound(sound) {
                *look = SoundLook::music();
            }
        }
        looks
    }

    /// The apps with a sound of their own.
    fn app_names(&self) -> Vec<String> {
        let sounds = self.info().sounds.iter().zip(&self.looks);
        sounds
            .filter(|(_, look)| look.kind == SoundKind::App)
            .filter_map(|(name, _)| name.clone())
            .collect()
    }

    /// Shows colors that were just learned.
    pub fn update_colors(&mut self, app: &App) {
        self.looks = self.read_looks(app);
        self.show(app);
    }

    pub fn id(&self) -> u64 {
        self.id
    }

    pub fn footage(&self) -> &Footage {
        &self.project.footage
    }

    pub(super) fn info(&self) -> &ClipInfo {
        self.project.footage.info()
    }

    pub fn game(&self) -> &str {
        &self.project.game
    }

    pub fn edit(&self) -> &ClipEdit {
        self.project.history.current()
    }

    /// Everything in `edit` is now in a file of its own.
    pub fn mark_saved(&mut self, app: &App, edit: ClipEdit) {
        self.project.saved = Some(edit);
        self.keep_draft(app);
        self.show_actions(app);
    }

    /// Stores what is not in a file yet, or removes a draft that is not needed
    /// anymore.
    pub fn keep_draft(&mut self, app: &App) {
        self.draft_pause.stop();
        let store = DraftStore::for_user();
        if self.project.is_saved() {
            // An unusable draft may work again once its clips are back.
            if self.project.draft == DraftState::Stored {
                store.remove(self.footage().first_path());
                self.project.draft = DraftState::None;
            }
            return;
        }
        let footage = self.footage();
        let (paths, edit) = footage.needed_for(self.edit());
        // The needed files are the first ones, so their numbers stay the same.
        let files = paths.enumerate();
        let files = files.map(|(number, path)| (path, footage.is_music(number)));
        let draft = Draft::new(files, edit);
        let room = match self.project.draft {
            DraftState::Unusable => store.set_aside(footage.first_path()),
            DraftState::None | DraftState::Stored => Ok(()),
        };
        match room.and_then(|()| store.save(&draft)) {
            Ok(()) => self.project.draft = DraftState::Stored,
            Err(error) => app
                .toasts
                .problem(app, "editor.draft_failed", &error.to_string()),
        }
    }

    /// Uses files of `footage`, which has all files from before. Clips continue
    /// at the end, and music starts at the playhead.
    pub fn extend(&mut self, app: &App, footage: Footage, files: &[usize]) {
        self.stop(app);
        let (end, here) = (self.edit().length(), self.position);
        let was_whole = self.view.is_whole();
        let is_new = footage != *self.footage();
        let before = std::mem::replace(&mut self.project.footage, footage.clone());
        let returned = |file| before.is_missing(file) && !footage.is_missing(file);
        let mut music = Vec::new();
        self.project.history.change(|edit| {
            // What was only missing is heard again where it was.
            for &file in files.iter().filter(|&&file| !returned(file)) {
                music.extend(footage.place(edit, file, here));
            }
        });
        let start = if self.edit().length() > end {
            end
        } else {
            here
        };
        if !music.is_empty() {
            self.selected_zoom = None;
            self.selection = music;
        }
        if is_new {
            // The player only knows the files it was opened with.
            self.player = start_player(app, self.id, footage, self.edit().clone());
            self.preview_size = FIRST_SIZE;
            self.footage_changed(app);
        }
        self.edit_changed(app);
        if was_whole {
            self.view.fit(self.edit().content_end());
        }
        self.seek(app, start);
        self.view_changed(app);
        self.keep_draft(app);
    }

    // What arrives from other threads.

    pub fn show_peaks(&mut self, app: &App, peaks: Vec<Peaks>) {
        // After a clip was added, more is known than what was read again so far.
        let known = |peaks: &[Peaks]| peaks.iter().map(Peaks::length).max();
        if known(&peaks) >= known(&self.peaks) {
            self.peaks = peaks;
            self.show(app);
        }
    }

    /// `place` is the time of the picture and the height that was asked for.
    fn show_thumbnail(
        &mut self,
        app: &App,
        place: (i64, u32),
        picture: SharedPixelBuffer<Rgb8Pixel>,
    ) {
        self.with_scene(|timeline, scene| timeline.add_thumbnail(app, scene, place, picture));
        self.show_color_previews(app);
    }

    // Playing.

    pub fn toggle_play(&mut self, app: &App) {
        if self.is_playing {
            self.stop(app);
        } else {
            self.player.play();
            self.set_playing(app, true);
        }
    }

    /// Starts or stops repeating the selection.
    pub fn toggle_loop(&mut self, app: &App) {
        self.is_looping = !self.is_looping;
        if let Some(part) = self.looped() {
            self.seek(app, part.start);
            self.player.play();
            self.set_playing(app, true);
        } else {
            self.is_looping = false;
        }
        self.show(app);
    }

    /// What is repeated, if enough of it is part of the result.
    fn looped(&self) -> Option<Span> {
        if !self.is_looping {
            return None;
        }
        let spans = self.selection.iter().map(|&item| self.edit().span_of(item));
        let spans: Vec<_> = spans.flatten().collect();
        let part = Span {
            start: spans.iter().map(|span| span.start).min()?,
            end: spans.iter().map(|span| span.end).max()?,
        };
        let part = part.within(Span::between(0, self.edit().length()));
        (part.length() >= SHORTEST_LOOP).then_some(part)
    }

    pub fn stop(&mut self, app: &App) {
        self.player.pause();
        self.set_playing(app, false);
    }

    pub fn step(&mut self, app: &App, forward: bool, is_long: bool) {
        let distance = if is_long {
            LONG_STEP
        } else {
            self.info().frame_length()
        };
        self.stop(app);
        let time = self.position + if forward { distance } else { -distance };
        self.seek(app, time);
    }

    /// Moves by some seconds and continues playing.
    pub fn jump(&mut self, app: &App, seconds: i32) {
        self.seek(app, self.position + i64::from(seconds) * 1_000_000);
    }

    pub fn go_to_edge(&mut self, app: &App, is_end: bool) {
        self.seek(app, if is_end { self.edit().length() } else { 0 });
    }

    /// Goes to where the next picture starts, or the one before.
    pub fn go_to_cut(&mut self, app: &App, forward: bool) {
        let edges = self.edit().placed().map(|(span, _)| span.start);
        let edges = edges.chain([self.edit().length()]);
        let target = if forward {
            edges.filter(|&edge| edge > self.position).min()
        } else {
            edges.filter(|&edge| edge < self.position).max()
        };
        if let Some(target) = target {
            self.seek(app, target);
        }
    }

    pub fn go_to_mark(&mut self, app: &App, index: usize) {
        let marks = marks::on_timeline(self.edit(), &self.marks);
        if let Some(&mark) = marks.get(index) {
            self.seek(app, mark);
        }
    }

    /// Follows the mouse. The sound would only stutter meanwhile.
    pub fn scrub(&mut self, app: &App, at: f32) {
        if self.is_playing {
            self.stop(app);
            self.resumes = true;
        }
        self.seek(app, self.view.time_at(at));
    }

    pub fn scrub_done(&mut self, app: &App) {
        if std::mem::take(&mut self.resumes) {
            self.player.play();
            self.set_playing(app, true);
        }
    }

    pub(super) fn seek(&mut self, app: &App, time: i64) {
        self.position = time.clamp(0, self.edit().length());
        self.player.seek(self.position);
        self.position_changed(app);
    }

    fn position_changed(&mut self, app: &App) {
        // While the mouse holds something, the timeline must not run away.
        if self.press.is_none() && self.view.follow(self.position) {
            self.view_changed(app);
        } else if self.current.shown != self.current_picture() {
            self.show(app);
        } else {
            self.show_position(app);
        }
    }

    /// Saves what the preview shows, in full size.
    pub fn save_picture(&mut self, app: &App) {
        self.stop(app);
        let folder = app.settings.borrow().output_folder.clone();
        let game = self.game().to_owned();
        let (footage, edit) = (self.footage().clone(), self.edit().clone());
        let (id, time) = (self.id, self.position);
        std::thread::spawn(move || {
            let saved = new_picture(&folder, PICTURE, Some(&game))
                .map_err(|error| error.to_string())
                .and_then(|target| {
                    save_still(&footage, &edit, time, &target)
                        .map(|()| target)
                        .map_err(|error| error.to_string())
                });
            in_session(id, |app, _| match saved {
                Ok(target) => app.toasts.saved(app, "editor.picture_saved", target),
                Err(reason) => app.toasts.problem(app, "editor.picture_failed", &reason),
            });
        });
    }

    // Changing the whole clip.

    pub fn toggle_link(&mut self, app: &App) {
        self.is_linked = !self.is_linked;
        self.show(app);
    }

    pub fn toggle_magnet(&mut self, app: &App) {
        self.is_magnetic = !self.is_magnetic;
        self.show(app);
    }

    pub fn gesture_done(&mut self) {
        self.project.history.end_gesture();
        self.unpin_current();
    }

    /// The sound in a place of the list.
    fn sound_at(&self, place: i32) -> Option<usize> {
        self.edit().order.get(usize::try_from(place).ok()?).copied()
    }

    pub fn move_sound(&mut self, app: &App, from: i32, to: i32) {
        let (Ok(from), Ok(to)) = (usize::try_from(from), usize::try_from(to)) else {
            return;
        };
        if self
            .project
            .history
            .change(|edit| edit.move_track(from, to))
        {
            self.edit_changed(app);
        }
    }

    /// Lets only one sound be heard, or all of them again.
    pub fn toggle_solo(&mut self, app: &App, place: i32) {
        let sound = self.sound_at(place);
        self.solo = if self.solo == sound { None } else { sound };
        self.edit_changed(app);
    }

    pub fn mute(&mut self, app: &App, place: i32) {
        let Some(sound) = self.sound_at(place) else {
            return;
        };
        self.project.history.change(|edit| {
            if let Some(track) = edit.tracks.get_mut(sound) {
                track.muted = !track.muted;
            }
        });
        self.edit_changed(app);
    }

    pub fn set_volume(&mut self, app: &App, place: i32, volume: f32) {
        let Some(sound) = self.sound_at(place) else {
            return;
        };
        self.project
            .history
            .change_during(Gesture::Volume(sound), |edit| {
                if let Some(track) = edit.tracks.get_mut(sound) {
                    track.volume = rounded_volume(volume);
                    track.muted = false;
                }
            });
        self.edit_changed(app);
    }

    pub fn undo(&mut self, app: &App) {
        stop_typing(app);
        if self.project.history.undo() {
            self.selected_zoom = None;
            self.edit_changed(app);
        }
    }

    pub fn redo(&mut self, app: &App) {
        stop_typing(app);
        if self.project.history.redo() {
            self.selected_zoom = None;
            self.edit_changed(app);
        }
    }

    pub(super) fn edit_changed(&mut self, app: &App) {
        clip_bin::edited(app);
        self.size_pause.start(TimerMode::SingleShot, PAUSE, || {
            with_session(export_panel::edit_changed);
        });
        let edit = self.project.history.current();
        self.player.set_edit(match self.solo {
            Some(sound) => edit.with_only(sound),
            None => edit.clone(),
        });
        self.selection.retain(|&item| edit.span_of(item).is_some());
        let length = edit.length();
        self.view.set_content(edit.content_end());
        if self.position > length {
            self.position = length;
            self.player.seek(length);
        }
        self.view_changed(app);
        self.draft_pause
            .start(TimerMode::SingleShot, DRAFT_DELAY, || {
                with_session(|app, session| session.keep_draft(app));
            });
    }

    // Looking at it.

    pub fn zoom(&mut self, app: &App, factor: f32, at: f32) {
        let at = if at < 0.0 { self.fixed_point() } else { at };
        self.view.zoom(factor, at);
        self.view_changed(app);
    }

    pub fn set_scale(&mut self, app: &App, scale: f32) {
        self.view.set_scale(scale, self.fixed_point());
        self.view_changed(app);
    }

    /// Without the mouse, zooming goes to the playhead.
    fn fixed_point(&self) -> f32 {
        let playhead = self.view.to_fraction(self.position);
        if (0.0..=1.0).contains(&playhead) {
            playhead
        } else {
            0.5
        }
    }

    /// Shows everything at once.
    pub fn fit(&mut self, app: &App) {
        self.view.fit(self.edit().content_end());
        self.view_changed(app);
    }

    pub fn scroll(&mut self, app: &App, distance: f32) {
        self.view.scroll(distance);
        self.view_changed(app);
    }

    pub fn resized(&mut self, app: &App) {
        self.view_changed(app);
    }

    fn view_changed(&mut self, app: &App) {
        self.show(app);
        self.pause.start(TimerMode::SingleShot, PAUSE, || {
            with_session(|app, session| session.load_pictures(app));
        });
    }

    fn load_pictures(&mut self, app: &App) {
        let state = app.ui.global::<EditorState>();
        let scale = app.ui.window().scale_factor();
        let area = (state.get_preview_width(), state.get_preview_height());
        if area.0 > 0.0 && area.1 > 0.0 {
            let area = (area.0 * scale, area.1 * scale);
            let size = fit(self.info().size, area, LARGEST_PREVIEW);
            if size != self.preview_size {
                self.preview_size = size;
                self.player.set_size(size);
            }
        }
        let (missing, height) =
            self.with_scene(|timeline, scene| timeline.missing_thumbnails(app, scene));
        if !missing.is_empty() {
            let footage = self.footage().clone();
            let id = self.id;
            let show = move |time, pixels| {
                in_session(id, move |app, session| {
                    session.show_thumbnail(app, (time, height), pixels);
                });
            };
            loading::thumbnails(footage, missing, height, &self.thumbnails, show);
        }
    }

    fn set_playing(&mut self, app: &App, is_playing: bool) {
        self.is_playing = is_playing;
        app.ui.global::<EditorState>().set_is_playing(is_playing);
    }

    /// Runs `action` with the timeline and everything it shows.
    fn with_scene<T>(&mut self, action: impl FnOnce(&mut Timeline, &Scene<'_>) -> T) -> T {
        let selected = self.affected();
        let current = self.current_picture();
        let clips = self.footage().spans();
        action(
            &mut self.timeline,
            &Scene {
                info: self.project.footage.info(),
                edit: self.project.history.current(),
                clips: &clips,
                view: &self.view,
                selected: &selected,
                chosen: &self.selection,
                selected_zoom: self.selected_zoom,
                current,
                overlay: &self.overlay,
                solo: self.solo,
                looks: &self.looks,
                names: &self.names,
                marks: &self.marks,
                peaks: &self.peaks,
            },
        )
    }

    pub(super) fn show(&mut self, app: &App) {
        self.is_looping &= !self.selection.is_empty();
        self.current.shown = self.current_picture();
        self.show_actions(app);
        self.with_scene(|timeline, scene| timeline.show(app, scene));
        self.show_position(app);
    }

    /// Tells the buttons and the menu what is possible.
    fn show_actions(&self, app: &App) {
        let state = app.ui.global::<EditorState>();
        state.set_can_undo(self.project.history.can_undo());
        state.set_can_redo(self.project.history.can_redo());
        state.set_needs_draft(!self.project.is_saved());
        state.set_can_paste(self.copied.is_some());
        state.set_is_looping(self.is_looping);
        state.set_is_linked(self.is_linked);
        state.set_is_magnetic(self.is_magnetic);
        state.set_selected_count(self.selection.len() as i32);
        let sounds = self.sound_state();
        state.set_has_sounds(!self.affected_sounds().is_empty());
        state.set_piece_volume(sounds.volume);
        state.set_fades_in(sounds.fades_in);
        state.set_fades_out(sounds.fades_out);
        self.show_settings(app);
    }

    fn show_position(&mut self, app: &App) {
        app.ui.global::<EditorState>().set_can_pan(self.can_pan());
        Timeline::show_position(app, &self.view, self.edit().length(), self.position);
        self.show_color_previews(app);
    }
}

impl PlayerView for Session {
    fn show_picture(&mut self, app: &App, picture: SharedPixelBuffer<Rgb8Pixel>) {
        app.ui
            .global::<EditorState>()
            .set_picture(Image::from_rgb8(picture));
    }

    fn show_playback(&mut self, app: &App, position: Position) {
        // The last report may arrive after the user already stopped or went on.
        if !self.is_playing || !self.player.is_current(position) {
            return;
        }
        let position = position.time;
        if let Some(part) = self.looped()
            && !part.contains(position)
        {
            self.seek(app, part.start);
            return;
        }
        self.position = position;
        self.position_changed(app);
    }

    fn playback_ended(&mut self, app: &App) {
        match self.looped() {
            Some(part) if self.is_playing => {
                self.seek(app, part.start);
                self.player.play();
            }
            _ => self.set_playing(app, false),
        }
    }

    fn player_failed(&mut self, app: &App, reason: &str) {
        self.set_playing(app, false);
        app.toasts.problem(app, "editor.play_failed", reason);
    }
}

fn start_player(app: &App, id: u64, footage: Footage, edit: ClipEdit) -> Player {
    let player = player_link::start(footage, edit, FIRST_SIZE, move |report| {
        in_session(id, move |app, session| report(app, session));
    });
    player.set_volume(preview_sound::gain(app));
    player
}

/// The largest size inside of `area` with the shape of the video.
pub fn fit((width, height): (u32, u32), area: (f32, f32), largest: (u32, u32)) -> (u32, u32) {
    let (width, height) = (width.max(1) as f32, height.max(1) as f32);
    let scale = (area.0.min(largest.0 as f32) / width)
        .min(area.1.min(largest.1 as f32) / height)
        .min(1.0);
    let size = |length: f32| ((length * scale).round() as u32).max(1);
    (size(width), size(height))
}

#[cfg(test)]
mod tests {
    use super::{LARGEST_PREVIEW, fit};

    #[test]
    fn fits_the_preview_into_the_page() {
        assert_eq!(
            fit((1920, 1080), (960.0, 900.0), LARGEST_PREVIEW),
            (960, 540)
        );
        assert_eq!(
            fit((1920, 1080), (4000.0, 270.0), LARGEST_PREVIEW),
            (480, 270)
        );
        // Small videos are not made larger, and large ones not huge.
        assert_eq!(
            fit((640, 360), (3000.0, 3000.0), LARGEST_PREVIEW),
            (640, 360)
        );
        assert_eq!(
            fit((3840, 2160), (3840.0, 2160.0), LARGEST_PREVIEW),
            (1920, 1080)
        );
    }
}
