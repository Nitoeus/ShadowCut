//! Turns the state of a session into what the timeline draws.

use std::rc::Rc;

use shadowcut_editor::{ClipEdit, ClipInfo, Item, Peaks, SoundPiece, Span, TrackEdit};
use shadowcut_i18n::Texts;
use slint::{
    ComponentHandle, Image, Model, ModelRc, Rgb8Pixel, Rgba8Pixel, SharedPixelBuffer, VecModel,
};

use super::marks;
use super::pointer::Overlay;
use super::settings::{decimal, seconds_text};
use super::tiles::{Scale, ShownPicture, Tiles};
use super::view::{View, exact_clock};
use super::zooms::{ChosenZoom, visible_zooms};
use crate::app::App;
use crate::sound_look::SoundLook;
use crate::ui::{
    EditorState, MarkView, PieceView, RulerTick, SoundRow, SpanView, Thumbnail, ZoomView,
};

/// The space between two labels of the ruler.
const TICK_DISTANCE: f32 = 80.0;

/// The lists that the timeline draws.
pub struct Timeline {
    pictures: Rc<VecModel<PieceView>>,
    thumbnails: Rc<VecModel<Thumbnail>>,
    sounds: Rc<VecModel<SoundRow>>,
    /// The pieces of each row in `sounds`.
    sound_pieces: Vec<Rc<VecModel<PieceView>>>,
    zooms: Rc<VecModel<ZoomView>>,
    /// All pictures, for the small map.
    map: Rc<VecModel<SpanView>>,
    ticks: Rc<VecModel<RulerTick>>,
    marks: Rc<VecModel<MarkView>>,
    tiles: Tiles,
}

/// Everything that decides how the timeline looks.
pub struct Scene<'a> {
    pub info: &'a ClipInfo,
    pub edit: &'a ClipEdit,
    /// Where each clip is in the footage.
    pub clips: &'a [Span],
    pub view: &'a View,
    pub selected: &'a [Item],
    /// Selected themselves, not only through their pictures.
    pub chosen: &'a [Item],
    pub selected_zoom: Option<ChosenZoom>,
    /// The picture whose settings are shown, although nothing is selected.
    pub current: Option<u32>,
    pub overlay: &'a Overlay,
    pub solo: Option<usize>,
    pub looks: &'a [SoundLook],
    /// What the clips in `clips` are called.
    pub names: &'a [String],
    /// What was marked during the recordings, as times in the footage.
    pub marks: &'a [i64],
    pub peaks: &'a [Peaks],
}

impl Scene<'_> {
    /// Where a piece is shown, which may differ while the mouse moves it.
    fn shown(&self, item: Item, span: Span) -> Span {
        let by = if self.overlay.shifted.contains(&item) {
            self.overlay.by
        } else {
            0
        };
        Span {
            start: span.start + by,
            end: span.end + by,
        }
    }

    fn is_lifted(&self, item: Item) -> bool {
        self.overlay.are_lifted && self.overlay.shifted.contains(&item)
    }

    /// Far away edges would be too large numbers for the screen.
    fn place(&self, time: i64) -> f32 {
        self.view.to_fraction(time).clamp(-0.1, 1.1)
    }

    fn is_visible(&self, span: Span) -> bool {
        !span.within(self.view.span()).is_empty()
    }

    /// A line of the timeline, or one that is not visible.
    fn line(&self, time: Option<i64>) -> f32 {
        time.map_or(-1.0, |time| self.view.to_fraction(time))
    }

    fn piece(&self, item: Item, span: Span, label: String) -> PieceView {
        PieceView {
            start: self.place(span.start),
            end: self.place(span.end),
            selected: self.selected.contains(&item),
            chosen: self.chosen.contains(&item),
            lifted: self.is_lifted(item),
            label: label.into(),
            ..PieceView::default()
        }
    }

    /// The pictures in the order in which they are drawn.
    fn shown_pictures(&self) -> Vec<ShownPicture> {
        let mut pictures: Vec<_> = self
            .edit
            .placed()
            .map(|(span, piece)| {
                let item = Item::Picture(piece.id);
                let clip = self.clips.iter().find(|c| c.contains(piece.source.start));
                ShownPicture {
                    span: self.shown(item, span),
                    source: piece.source.start,
                    clip: clip.map_or(0, |clip| clip.start),
                    is_lifted: self.is_lifted(item),
                }
            })
            .collect();
        pictures.sort_by_key(|picture| picture.is_lifted);
        pictures
    }
}

impl Timeline {
    pub fn new(app: &App) -> Self {
        let timeline = Self {
            pictures: Rc::default(),
            thumbnails: Rc::default(),
            sounds: Rc::default(),
            sound_pieces: Vec::new(),
            zooms: Rc::default(),
            map: Rc::default(),
            ticks: Rc::default(),
            marks: Rc::default(),
            tiles: Tiles::default(),
        };
        let state = app.ui.global::<EditorState>();
        state.set_pictures(ModelRc::from(Rc::clone(&timeline.pictures)));
        state.set_thumbnails(ModelRc::from(Rc::clone(&timeline.thumbnails)));
        state.set_sounds(ModelRc::from(Rc::clone(&timeline.sounds)));
        state.set_zooms(ModelRc::from(Rc::clone(&timeline.zooms)));
        state.set_map(ModelRc::from(Rc::clone(&timeline.map)));
        state.set_ticks(ModelRc::from(Rc::clone(&timeline.ticks)));
        state.set_marks(ModelRc::from(Rc::clone(&timeline.marks)));
        timeline
    }

    pub fn show(&mut self, app: &App, scene: &Scene<'_>) {
        let state = app.ui.global::<EditorState>();
        let view = scene.view;
        let (start, size) = view.in_clip();
        state.set_view_start(start);
        state.set_view_size(size);
        state.set_scale(view.scale());
        // While a gap is open, the end is shown later as well.
        let gap = if scene.overlay.are_lifted {
            0
        } else {
            scene.overlay.by
        };
        state.set_result_end(view.to_fraction(scene.edit.length() + gap));
        state.set_guide(scene.line(scene.overlay.guide));
        state.set_drop(scene.line(scene.overlay.drop));
        let marked = scene.overlay.marked;
        state.set_is_marking(marked.is_some());
        let marked = marked.map_or((0.0, 0.0), |span| {
            (scene.place(span.start), scene.place(span.end))
        });
        state.set_marked_start(marked.0);
        state.set_marked_end(marked.1);

        let most_ticks = (state.get_timeline_width() / TICK_DISTANCE) as usize;
        let ticks = view.ticks(most_ticks).into_iter();
        let ticks = ticks.map(|(position, label)| RulerTick {
            position,
            label: label.into(),
        });
        update(&self.ticks, ticks.collect());
        // All of them, so that the session finds each at the same place.
        let marks = marks::on_timeline(scene.edit, scene.marks).into_iter();
        let marks = marks.map(|time| MarkView {
            position: scene.place(time),
            label: exact_clock(time, 1).into(),
        });
        update(&self.marks, marks.collect());
        let map = scene.edit.placed().map(|(span, _)| SpanView {
            start: view.to_clip_fraction(span.start),
            end: view.to_clip_fraction(span.end),
        });
        update(&self.map, map.collect());

        self.show_pictures(app, scene);
        self.show_zooms(app, scene);
        self.show_sounds(app, scene);
    }

    fn show_pictures(&self, app: &App, scene: &Scene<'_>) {
        let name = app.texts().get("editor.video");
        let has_several = scene.edit.pictures().len() > 1;
        let pieces = scene.edit.placed().enumerate();
        let pieces = pieces.filter_map(|(index, (span, piece))| {
            let item = Item::Picture(piece.id);
            let shown = scene.shown(item, span);
            let start = piece.source.start;
            let clip = scene.clips.iter().position(|clip| clip.contains(start));
            let clip = clip.and_then(|clip| scene.names.get(clip));
            let clip = clip.filter(|_| scene.clips.len() > 1);
            scene.is_visible(shown).then(|| PieceView {
                title: (index + 1).to_string().into(),
                length: exact_clock(span.length(), 1).into(),
                clip: clip.map_or("", String::as_str).into(),
                current: has_several && scene.current == Some(piece.id),
                ..scene.piece(item, shown, describe(&name, index, span))
            })
        });
        update(&self.pictures, pieces.collect());
        self.show_thumbnails(app, scene);
    }

    fn show_thumbnails(&self, app: &App, scene: &Scene<'_>) {
        let scale = scale(app, scene);
        let pictures = scene.shown_pictures().into_iter();
        let arranged = pictures.flat_map(|picture| self.tiles.arrange(picture, &scale));
        update(&self.thumbnails, arranged.collect());
    }

    /// The times of small pictures that must still be read, and their height.
    pub fn missing_thumbnails(&mut self, app: &App, scene: &Scene<'_>) -> (Vec<i64>, u32) {
        let scale = scale(app, scene);
        let missing = self.tiles.missing(&scene.shown_pictures(), &scale);
        (missing, scale.wanted_height())
    }

    pub fn add_thumbnail(
        &mut self,
        app: &App,
        scene: &Scene<'_>,
        (time, height): (i64, u32),
        picture: SharedPixelBuffer<Rgb8Pixel>,
    ) {
        self.tiles.add(time, height, picture);
        self.show_thumbnails(app, scene);
    }

    /// The small picture that is nearest to a time of the footage.
    pub fn picture_near(&self, time: i64) -> Option<((i64, u32), Image)> {
        let (place, picture) = self.tiles.closest(time)?;
        Some((place, picture.clone()))
    }

    fn show_zooms(&self, app: &App, scene: &Scene<'_>) {
        let state = app.ui.global::<EditorState>();
        let texts = app.texts();
        let mut selected = -1;
        let mut views = Vec::new();
        for (number, (chosen, span)) in visible_zooms(scene.edit).into_iter().enumerate() {
            let Some(zoom) = chosen.of(scene.edit) else {
                continue;
            };
            if scene.selected_zoom == Some(chosen) {
                selected = number as i32;
                state.set_zoom_factor(zoom.crop.factor);
            }
            let span = scene.shown(Item::Picture(chosen.picture), span);
            let factor = decimal(zoom.crop.factor, &texts);
            views.push(ZoomView {
                start: scene.place(span.start),
                end: scene.place(span.end),
                label: format!("{factor}×").into(),
                length: seconds_text(span.length(), &texts).into(),
                description: texts.with("editor.zoomed", "factor", &factor).into(),
            });
        }
        update(&self.zooms, views);
        state.set_selected_zoom(selected);
    }

    fn show_sounds(&mut self, app: &App, scene: &Scene<'_>) {
        let count = scene.edit.order.len();
        self.sound_pieces.resize_with(count, Rc::default);
        let mut rows = Vec::with_capacity(count);
        for (&index, pieces) in scene.edit.order.iter().zip(&self.sound_pieces) {
            let (Some(track), Some(look)) = (scene.edit.tracks.get(index), scene.looks.get(index))
            else {
                continue;
            };
            let name = sound_name(scene.info, index, &app.texts());
            let views = track.pieces.iter().enumerate();
            let views = views.filter_map(|(number, piece)| {
                let item = Item::Sound(index, piece.id);
                let shown = scene.shown(item, piece.span());
                let (fade_in, fade_out) = piece.heard_fades();
                scene.is_visible(shown).then(|| PieceView {
                    fade_in: scene.place(shown.start + fade_in),
                    fade_out: scene.place(shown.end - fade_out),
                    ..scene.piece(item, shown, describe(&name, number, shown))
                })
            });
            update(pieces, views.collect());
            rows.push(SoundRow {
                name: name.into(),
                kind: look.kind,
                brand: look.brand,
                muted: track.muted,
                solo: scene.solo == Some(index),
                silenced: scene.solo.map_or(track.muted, |solo| solo != index),
                volume: track.volume,
                waveform: draw_waveform(app, scene, index, track),
                pieces: ModelRc::from(Rc::clone(pieces)),
            });
        }
        update(&self.sounds, rows);
    }

    pub fn show_position(app: &App, view: &View, length: i64, position: i64) {
        let state = app.ui.global::<EditorState>();
        state.set_playhead(view.to_fraction(position));
        state.set_clip_playhead(view.to_clip_fraction(position));
        state.set_time(exact_clock(position, 1).into());
        state.set_total(exact_clock(length, 1).into());
    }
}

/// What a sound of the footage is called.
pub fn sound_name(info: &ClipInfo, index: usize, texts: &Texts) -> String {
    let name = info.sounds.get(index).cloned().flatten();
    name.unwrap_or_else(|| {
        let number = (index + 1).to_string();
        texts.with("editor.sound", "number", &number)
    })
}

/// Read aloud, such as `Game 2, 0:05.3`.
fn describe(name: &str, index: usize, span: Span) -> String {
    format!("{name} {}, {}", index + 1, exact_clock(span.length(), 1))
}

fn scale(app: &App, scene: &Scene<'_>) -> Scale {
    let (width, height) = scene.info.size;
    let state = app.ui.global::<EditorState>();
    let tile_height = state.get_picture_height();
    Scale {
        view: scene.view.span(),
        width: state.get_timeline_width(),
        tile_width: tile_height * width as f32 / height.max(1) as f32,
        tile_height,
        pixels: app.ui.window().scale_factor(),
    }
}

/// Changes only the rows that differ, so everything else stays alive.
fn update<T: Clone + PartialEq + 'static>(model: &VecModel<T>, rows: Vec<T>) {
    while model.row_count() > rows.len() {
        model.remove(model.row_count() - 1);
    }
    for (index, row) in rows.into_iter().enumerate() {
        match model.row_data(index) {
            Some(known) if known == row => {}
            Some(_) => model.set_row_data(index, row),
            None => model.push(row),
        }
    }
}

/// Draws all pieces of a sound into one picture, as white pixels that the page
/// colors.
fn draw_waveform(app: &App, scene: &Scene<'_>, index: usize, track: &TrackEdit) -> Image {
    let state = app.ui.global::<EditorState>();
    let factor = app.ui.window().scale_factor();
    let width = (state.get_timeline_width() * factor).round().max(0.0) as usize;
    let height = (state.get_waveform_height() * factor).round().max(0.0) as usize;
    let Some(peaks) = scene.peaks.get(index).filter(|_| width * height > 0) else {
        return Image::default();
    };
    let view = scene.view.span();
    let time = |column: usize| view.start + view.length() * column as i64 / width as i64;
    let column = |time: i64| {
        let part = (time - view.start) as f64 / view.length() as f64;
        (part * width as f64).round().clamp(0.0, width as f64) as usize
    };
    let mut opacity = vec![0; width * height];
    let mut pieces: Vec<&SoundPiece> = track.pieces.iter().collect();
    pieces.sort_by_key(|piece| scene.is_lifted(Item::Sound(index, piece.id)));
    for piece in pieces {
        let own = piece.span();
        let shown = scene.shown(Item::Sound(index, piece.id), own);
        let moved = shown.start - own.start;
        let columns = column(shown.start)..column(shown.end);
        peaks.draw(&mut opacity, (width, height), columns, |column| {
            let start = time(column) - moved;
            let end = time(column + 1) - moved;
            let source = piece.source.start - own.start;
            let part = Span {
                start: start + source,
                end: end + source,
            };
            (part, track.volume * piece.loudness(start))
        });
    }
    let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(width as u32, height as u32);
    for (pixel, &alpha) in buffer.make_mut_slice().iter_mut().zip(&opacity) {
        // The color has to be multiplied already.
        *pixel = Rgba8Pixel::new(alpha, alpha, alpha, alpha);
    }
    Image::from_rgba8_premultiplied(buffer)
}
