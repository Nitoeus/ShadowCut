//! The settings of the chosen pieces or zoom, for the panel next to the preview.

use shadowcut_editor::{
    Colors, Fade, Gesture, HIGHEST_ZOOM, Item, LOUDEST, LOWEST_ZOOM, SHORTEST_ZOOM, Style,
};
use shadowcut_i18n::{Language, Texts};
use slint::ComponentHandle;

use super::picture_settings::is_of_picture;
use super::pieces::rounded_volume;
use super::session::Session;
use super::view::exact_clock;
use super::with_session;
use super::zooms::{ChosenZoom, NEW_ZOOM, visible_zooms};
use crate::app::App;
use crate::ui::{
    EditorState, ModuleView, SettingId, SettingModule, SettingView, SoundSettings, ZoomSettings,
};

const SECOND: f32 = 1_000_000.0;
/// Longer fades can only be typed or pulled on the timeline.
pub const LONGEST_FADE: i64 = 10_000_000;
/// Around 0, the slider jumps to exactly that.
const POINTS_REACH: f32 = 0.03;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Unit {
    Times,
    Percent,
    /// From -100 to 100.
    Points,
    Seconds,
    /// A time on the timeline, in seconds.
    Clock,
}

/// A value and what it can become.
#[derive(Clone, Copy, Debug)]
pub struct Setting {
    pub value: f32,
    pub least: f32,
    pub most: f32,
    /// Where it returns to, if there is such a value.
    pub usual: Option<f32>,
    pub unit: Unit,
}

/// The keys belong to the page again, instead of a field with a number.
pub fn stop_typing(app: &App) {
    app.ui.global::<EditorState>().invoke_stop_typing();
}

pub fn connect(app: &App) {
    let state = app.ui.global::<EditorState>();
    state.on_set_setting(|id, at| with_session(|app, session| session.slide(app, id, at)));
    state.on_type_setting(|id, text| {
        with_session(|app, session| session.type_setting(app, id, &text));
    });
    state.on_reset_setting(|id| with_session(|app, session| session.reset_setting(app, id)));
    state.on_reset_module(|module| {
        with_session(|app, session| session.reset_module(app, module));
    });
    state.on_choose_colors(|preset| {
        with_session(|app, session| session.choose_colors(app, preset));
    });
    state.on_turn_picture(|| {
        with_session(|app, session| session.restyle(app, Style::turn));
    });
    state.on_mirror_picture(|is_upright| {
        with_session(|app, session| session.restyle(app, |style| style.mirror(is_upright)));
    });
    state.on_remove_zoom(|| {
        with_session(|app, session| {
            if let Some(zoom) = session.shown_zoom() {
                session.selected_zoom = Some(zoom);
                session.remove_zoom(app);
            }
        });
    });
}

impl Session {
    /// The chosen picture, if it is only one.
    fn chosen_picture(&self) -> Option<u32> {
        match self.chosen_pictures()[..] {
            [only] => Some(only),
            _ => None,
        }
    }

    /// The chosen zoom, or the only one of the selected picture.
    fn shown_zoom(&self) -> Option<ChosenZoom> {
        self.selected_zoom.or_else(|| {
            let mut zooms = self.zooms_of_selection();
            let first = zooms.next()?;
            zooms.next().is_none().then_some(first)
        })
    }

    fn zooms_of_selection(&self) -> impl Iterator<Item = ChosenZoom> {
        let picture = self.chosen_picture();
        let zooms = visible_zooms(self.edit()).into_iter();
        zooms
            .map(|(zoom, _)| zoom)
            .filter(move |zoom| Some(zoom.picture) == picture)
    }

    pub(super) fn show_settings(&self, app: &App) {
        let state = app.ui.global::<EditorState>();
        let texts = app.texts();
        let view = |id| {
            let setting = self.setting(id);
            setting.map_or_else(SettingView::default, |setting| setting.view(&texts))
        };
        let zoom = self.shown_zoom();
        state.set_has_picture(!self.chosen_pictures().is_empty());
        state.set_has_one_picture(self.chosen_picture().is_some());
        state.set_has_zoom(zoom.is_some());
        state.set_has_several_zooms(self.zooms_of_selection().count() > 1);
        let settings = ZoomSettings {
            factor: view(SettingId::Zoom),
            across: view(SettingId::Across),
            down: view(SettingId::Down),
            start: view(SettingId::Start),
            length: view(SettingId::Length),
        };
        state.set_zoom_module(ModuleView {
            summary: if zoom.is_some() {
                format!("{} · {}", settings.factor.text, settings.length.text).into()
            } else {
                Default::default()
            },
            // It has a button that removes it.
            can_reset: false,
        });
        state.set_zoom_settings(settings);
        let settings = SoundSettings {
            volume: view(SettingId::Volume),
            fade_in: view(SettingId::FadeIn),
            fade_out: view(SettingId::FadeOut),
        };
        state.set_sound_module(ModuleView {
            summary: settings.volume.text.clone(),
            can_reset: settings.volume.can_reset
                || settings.fade_in.can_reset
                || settings.fade_out.can_reset,
        });
        state.set_sound_settings(settings);
        self.show_picture_settings(app);
    }

    fn reset_module(&mut self, app: &App, module: SettingModule) {
        match module {
            SettingModule::Place => self.restyle(app, Style::reset_place),
            SettingModule::Color => self.restyle(app, |style| style.colors = Colors::default()),
            SettingModule::Fade => self.restyle(app, |style| {
                (style.fade_in, style.fade_out) = (Fade::default(), Fade::default());
            }),
            SettingModule::Zoom => {}
            SettingModule::Sound => {
                let items = self.affected_sounds();
                self.project.history.change(|edit| {
                    edit.for_sounds(&items, |piece| {
                        piece.volume = 1.0;
                        piece.set_fade(false, 0);
                        piece.set_fade(true, 0);
                    });
                });
                self.edit_changed(app);
            }
        }
    }

    fn setting(&self, id: SettingId) -> Option<Setting> {
        match id {
            _ if is_of_picture(id) => self.picture_setting(id),
            SettingId::Volume | SettingId::FadeIn | SettingId::FadeOut => self.sound_setting(id),
            _ => self.zoom_setting(id),
        }
    }

    fn sound_setting(&self, id: SettingId) -> Option<Setting> {
        let state = self.sound_state();
        if state.longest == 0 {
            return None;
        }
        if id == SettingId::Volume {
            return Some(Setting {
                value: state.volume,
                least: 0.0,
                most: LOUDEST,
                usual: Some(1.0),
                unit: Unit::Percent,
            });
        }
        let fade = if id == SettingId::FadeIn {
            state.fade_in
        } else {
            state.fade_out
        };
        Some(Setting {
            value: seconds(fade),
            least: 0.0,
            most: seconds(state.longest.min(LONGEST_FADE).max(fade)),
            usual: Some(0.0),
            unit: Unit::Seconds,
        })
    }

    fn zoom_setting(&self, id: SettingId) -> Option<Setting> {
        let chosen = self.shown_zoom()?;
        let edit = self.edit();
        let zoom = chosen.of(edit)?;
        let (across, down) = zoom.crop.place();
        let place = |value| Setting {
            value,
            least: 0.0,
            most: 1.0,
            usual: Some(0.5),
            unit: Unit::Percent,
        };
        match id {
            SettingId::Across => return Some(place(across)),
            SettingId::Down => return Some(place(down)),
            SettingId::Zoom => {
                return Some(Setting {
                    value: zoom.crop.factor,
                    least: LOWEST_ZOOM,
                    most: HIGHEST_ZOOM,
                    usual: Some(2.0),
                    unit: Unit::Times,
                });
            }
            _ => {}
        }
        let limits = edit.picture(chosen.picture)?.source;
        let offset = edit.span_of(Item::Picture(chosen.picture))?.start - limits.start;
        let (shown, room) = chosen.times(edit, limits)?;
        if id == SettingId::Start {
            return Some(Setting {
                value: seconds(shown.start + offset),
                least: seconds(room.start + offset),
                most: seconds((room.end - shown.length()).max(room.start) + offset),
                usual: None,
                unit: Unit::Clock,
            });
        }
        let most = seconds(room.end - shown.start);
        Some(Setting {
            value: seconds(shown.length()),
            least: seconds(SHORTEST_ZOOM).min(most),
            most,
            usual: Some(seconds(NEW_ZOOM).min(most)),
            unit: Unit::Seconds,
        })
    }

    /// Follows a slider, whose place is from 0 to 1.
    fn slide(&mut self, app: &App, id: SettingId, at: f32) {
        if let Some(setting) = self.setting(id) {
            let value = setting.rounded(setting.least + at * (setting.most - setting.least));
            let value = if id == SettingId::Volume {
                rounded_volume(value)
            } else if setting.unit == Unit::Points && value.abs() < POINTS_REACH {
                0.0
            } else {
                value
            };
            self.change_setting(app, id, setting, value);
        }
    }

    /// Follows the keyboard. What makes no sense yet is not finished.
    fn type_setting(&mut self, app: &App, id: SettingId, text: &str) {
        if let Some(setting) = self.setting(id)
            && let Some(value) = read(text, setting.unit)
        {
            self.change_setting(app, id, setting, value);
        }
    }

    fn reset_setting(&mut self, app: &App, id: SettingId) {
        self.gesture_done();
        if let Some(setting) = self.setting(id)
            && let Some(usual) = setting.usual
        {
            self.change_setting(app, id, setting, usual);
        }
        self.gesture_done();
    }

    fn change_setting(&mut self, app: &App, id: SettingId, setting: Setting, value: f32) {
        // Fades may be longer than their slider.
        let is_fade = matches!(id, SettingId::FadeIn | SettingId::FadeOut);
        let most = if is_fade { f32::MAX } else { setting.most };
        let value = value.clamp(setting.least, most.max(setting.least));
        if is_of_picture(id) {
            self.set_picture(app, id, value);
            return;
        }
        if is_fade || id == SettingId::Volume {
            let items = self.affected_sounds();
            self.project.history.change_during(Gesture::Sounds, |edit| {
                edit.for_sounds(&items, |piece| match id {
                    SettingId::Volume => piece.volume = value,
                    _ => {
                        let length = micros(value).min(piece.source.length());
                        piece.set_fade(id == SettingId::FadeOut, length);
                    }
                });
            });
            self.edit_changed(app);
            return;
        }
        let Some(zoom) = self.shown_zoom() else {
            return;
        };
        let edit = self.edit();
        let (Some(piece), Some(span)) = (
            edit.picture(zoom.picture),
            edit.span_of(Item::Picture(zoom.picture)),
        ) else {
            return;
        };
        let limits = piece.source;
        let offset = span.start - limits.start;
        let Some((shown, _)) = zoom.times(edit, limits) else {
            return;
        };
        self.change_zoom(app, zoom, |zooms, index| match id {
            SettingId::Zoom => zooms.set_factor(index, value),
            SettingId::Across => zooms.set_place(index, Some(value), None),
            SettingId::Down => zooms.set_place(index, None, Some(value)),
            SettingId::Start => zooms.move_to(index, micros(value) - offset, limits),
            _ => zooms.resize(index, true, shown.start + micros(value), limits),
        });
    }
}

impl Setting {
    pub fn view(self, texts: &Texts) -> SettingView {
        let range = self.most - self.least;
        let place = |value: f32| {
            if range > 0.0 {
                ((value - self.least) / range).clamp(0.0, 1.0)
            } else {
                0.0
            }
        };
        SettingView {
            at: place(self.value),
            // The ends of a slider need no mark.
            usual: self
                .usual
                .map(place)
                .filter(|&at| at > 0.0 && at < 1.0)
                .unwrap_or(-1.0),
            text: self.text(texts).into(),
            can_reset: self
                .usual
                .is_some_and(|usual| (usual - self.value).abs() > 0.004),
        }
    }

    fn text(self, texts: &Texts) -> String {
        match self.unit {
            Unit::Times => format!("{}×", decimal(self.value, texts)),
            Unit::Percent => {
                let percent = (self.value * 100.0).round().to_string();
                texts.with("unit.percent", "count", &percent)
            }
            Unit::Points => ((self.value * 100.0).round() as i32).to_string(),
            Unit::Seconds => seconds_text(micros(self.value), texts),
            Unit::Clock => exact_clock(micros(self.value), 1),
        }
    }

    /// Sliders leave out digits that nobody sees.
    fn rounded(self, value: f32) -> f32 {
        let steps = match self.unit {
            Unit::Times | Unit::Seconds | Unit::Clock => 10.0,
            Unit::Percent | Unit::Points => 100.0,
        };
        (value * steps).round() / steps
    }
}

fn decimal(value: f32, texts: &Texts) -> String {
    let text = format!("{value:.1}");
    let text = text.trim_end_matches(".0");
    match texts.language() {
        Language::English => text.to_owned(),
        Language::Turkish => text.replace('.', ","),
    }
}

/// A length such as `2,5 sn`.
pub fn seconds_text(length: i64, texts: &Texts) -> String {
    let count = decimal(seconds(length), texts);
    texts.with("unit.seconds_short", "count", &count)
}

pub fn seconds(micros: i64) -> f32 {
    micros as f32 / SECOND
}

pub fn micros(seconds: f32) -> i64 {
    (f64::from(seconds) * f64::from(SECOND)).round() as i64
}

/// Reads numbers such as `150%`, `1,5 s` and `1:05.5`, in every language.
fn read(text: &str, unit: Unit) -> Option<f32> {
    let digits: String = text
        .replace(',', ".")
        .chars()
        .filter(|c| c.is_ascii_digit() || matches!(c, '.' | ':'))
        .collect();
    let number = digits.split(':').try_fold(0.0, |total, part| {
        let part: f32 = part.parse().ok()?;
        Some(total * 60.0 + part)
    })?;
    Some(match unit {
        Unit::Percent => number / 100.0,
        Unit::Points if text.contains(['-', '−']) => -number / 100.0,
        Unit::Points => number / 100.0,
        _ => number,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_people_type() {
        assert_eq!(read("150%", Unit::Percent), Some(1.5));
        assert_eq!(read("%80", Unit::Percent), Some(0.8));
        assert_eq!(read("1,5 sn", Unit::Seconds), Some(1.5));
        assert_eq!(read("2.5×", Unit::Times), Some(2.5));
        assert_eq!(read("1:05.5", Unit::Clock), Some(65.5));
        assert_eq!(read("7", Unit::Clock), Some(7.0));
        assert_eq!(read("-35", Unit::Points), Some(-0.35));
        assert_eq!(read("35", Unit::Points), Some(0.35));
        assert_eq!(read("-", Unit::Points), None);
        for text in ["", "sn", "1:", "1.2.3"] {
            assert_eq!(read(text, Unit::Seconds), None, "{text}");
        }
    }

    #[test]
    fn what_is_shown_can_be_typed_again() {
        for language in Language::ALL {
            let texts = Texts::new(language);
            for (value, unit) in [
                (2.5, Unit::Times),
                (0.37, Unit::Percent),
                (3.0, Unit::Seconds),
                (61.5, Unit::Clock),
                (-0.42, Unit::Points),
            ] {
                let setting = Setting {
                    value,
                    least: 0.0,
                    most: 100.0,
                    usual: Some(value),
                    unit,
                };
                let view = setting.view(&texts);
                let again = read(&view.text, unit).unwrap();
                assert!((again - value).abs() < 0.001, "{}", view.text);
                assert!(!view.can_reset);
            }
        }
    }
}
