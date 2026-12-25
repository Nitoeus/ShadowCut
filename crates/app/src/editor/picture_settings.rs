//! How the chosen pictures look: their place, colors and fades.

use shadowcut_editor::{Colors, Fade, Gesture, HIGHEST_ZOOM, Item, PicturePiece, Style};
use shadowcut_i18n::Texts;
use slint::ComponentHandle;

use super::session::Session;
use super::settings::{LONGEST_FADE, Setting, Unit, micros, seconds};
use crate::app::App;
use crate::ui::{EditorState, ModuleView, PictureSettings, SettingId, SettingView};

/// Ready-made colors in the order of the window. The first ones change nothing.
const PRESETS: [(&str, Colors); 4] = [
    ("setting.original", colors(0.0, 0.0, 0.0, 0.0)),
    ("setting.vivid", colors(0.05, 0.15, 0.35, 0.0)),
    ("setting.warm", colors(0.05, 0.05, 0.05, 0.4)),
    ("setting.gray", colors(0.0, 0.1, -1.0, 0.0)),
];

const fn colors(brightness: f32, contrast: f32, saturation: f32, warmth: f32) -> Colors {
    Colors {
        brightness,
        contrast,
        saturation,
        warmth,
    }
}

/// Whether a setting belongs to whole pictures, and not to a zoom or a sound.
pub fn is_of_picture(id: SettingId) -> bool {
    matches!(
        id,
        SettingId::Size
            | SettingId::PlaceAcross
            | SettingId::PlaceDown
            | SettingId::Brightness
            | SettingId::Contrast
            | SettingId::Saturation
            | SettingId::Warmth
            | SettingId::Appear
            | SettingId::Vanish
    )
}

impl Session {
    /// The pictures that the panel changes: the selected ones, or the only one.
    pub(super) fn chosen_pictures(&self) -> Vec<u32> {
        if let Some(zoom) = self.selected_zoom {
            return vec![zoom.picture];
        }
        if self.selection.is_empty()
            && let [only] = self.edit().pictures()
        {
            return vec![only.id];
        }
        let pictures = self.selection.iter().filter_map(|item| match item {
            Item::Picture(id) => Some(*id),
            Item::Sound(..) => None,
        });
        pictures.collect()
    }

    /// Its values stand for all chosen pictures.
    fn first_picture(&self) -> Option<&PicturePiece> {
        self.edit().picture(*self.chosen_pictures().first()?)
    }

    pub(super) fn picture_setting(&self, id: SettingId) -> Option<Setting> {
        let piece = self.first_picture()?;
        let style = &piece.style;
        let place = |value| Setting {
            value,
            least: 0.0,
            most: 1.0,
            usual: Some(0.5),
            unit: Unit::Percent,
        };
        let color = |value| Setting {
            value,
            least: -1.0,
            most: 1.0,
            usual: Some(0.0),
            unit: Unit::Points,
        };
        let fade = |fade: Fade| Setting {
            value: seconds(fade.visible()),
            least: 0.0,
            most: seconds(piece.source.length().min(LONGEST_FADE)),
            usual: Some(0.0),
            unit: Unit::Seconds,
        };
        Some(match id {
            SettingId::Size => Setting {
                value: style.crop.factor,
                least: 1.0,
                most: HIGHEST_ZOOM,
                usual: Some(1.0),
                unit: Unit::Percent,
            },
            SettingId::PlaceAcross => place(style.crop.place().0),
            SettingId::PlaceDown => place(style.crop.place().1),
            SettingId::Brightness => color(style.colors.brightness),
            SettingId::Contrast => color(style.colors.contrast),
            SettingId::Saturation => color(style.colors.saturation),
            SettingId::Warmth => color(style.colors.warmth),
            SettingId::Appear => fade(style.fade_in),
            SettingId::Vanish => fade(style.fade_out),
            _ => return None,
        })
    }

    pub(super) fn set_picture(&mut self, app: &App, id: SettingId, value: f32) {
        let is_place = matches!(
            id,
            SettingId::Size | SettingId::PlaceAcross | SettingId::PlaceDown
        );
        let gesture = if is_place {
            Gesture::Place
        } else {
            Gesture::Look
        };
        self.change_styles(app, gesture, |style, length| {
            let fade = Fade::new(micros(value).min(length));
            match id {
                SettingId::Size => style.crop.enlarge(value, (0.5, 0.5)),
                SettingId::PlaceAcross => style.crop.set_place(Some(value), None),
                SettingId::PlaceDown => style.crop.set_place(None, Some(value)),
                SettingId::Brightness => style.colors.brightness = value,
                SettingId::Contrast => style.colors.contrast = value,
                SettingId::Saturation => style.colors.saturation = value,
                SettingId::Warmth => style.colors.warmth = value,
                SettingId::Appear => style.fade_in = fade,
                SettingId::Vanish => style.fade_out = fade,
                _ => {}
            }
        });
    }

    /// Changes all chosen pictures. `change` also receives their length.
    fn change_styles(
        &mut self,
        app: &App,
        gesture: Gesture,
        mut change: impl FnMut(&mut Style, i64),
    ) {
        let ids = self.chosen_pictures();
        let has_changed = self.project.history.change_during(gesture, |edit| {
            edit.for_pictures(&ids, |piece| {
                change(&mut piece.style, piece.source.length());
            });
        });
        if has_changed {
            self.edit_changed(app);
        }
    }

    /// Changes them with one click, which can be undone on its own.
    pub(super) fn restyle(&mut self, app: &App, change: impl Fn(&mut Style)) {
        self.gesture_done();
        self.change_styles(app, Gesture::Look, |style, _| change(style));
        self.gesture_done();
    }

    pub(super) fn choose_colors(&mut self, app: &App, preset: i32) {
        let preset = usize::try_from(preset).ok();
        if let Some((_, colors)) = preset.and_then(|index| PRESETS.get(index)) {
            self.restyle(app, |style| style.colors = *colors);
        }
    }

    pub(super) fn show_picture_settings(&self, app: &App) {
        let state = app.ui.global::<EditorState>();
        let texts = app.texts();
        let view = |id| {
            let setting = self.picture_setting(id);
            setting.map_or_else(SettingView::default, |setting| setting.view(&texts))
        };
        state.set_picture_settings(PictureSettings {
            size: view(SettingId::Size),
            across: view(SettingId::PlaceAcross),
            down: view(SettingId::PlaceDown),
            brightness: view(SettingId::Brightness),
            contrast: view(SettingId::Contrast),
            saturation: view(SettingId::Saturation),
            warmth: view(SettingId::Warmth),
            appear: view(SettingId::Appear),
            vanish: view(SettingId::Vanish),
        });
        let style = self.first_picture().map(|piece| piece.style);
        let style = style.unwrap_or_default();
        state.set_color_preset(preset_of(style.colors).map_or(-1, |index| index as i32));
        state.set_place_module(place_view(&style, &view(SettingId::Size)));
        state.set_color_module(color_view(style.colors, &texts));
        let (appear, vanish) = (view(SettingId::Appear), view(SettingId::Vanish));
        let has_fade = appear.can_reset || vanish.can_reset;
        state.set_fade_module(ModuleView {
            summary: summary(has_fade, || format!("{} / {}", appear.text, vanish.text)),
            can_reset: has_fade,
        });
    }
}

fn preset_of(colors: Colors) -> Option<usize> {
    PRESETS.iter().position(|(_, preset)| *preset == colors)
}

/// What a closed module shows. Nothing means that nothing was changed.
fn summary(is_changed: bool, text: impl FnOnce() -> String) -> slint::SharedString {
    if is_changed {
        text().into()
    } else {
        Default::default()
    }
}

fn place_view(style: &Style, size: &SettingView) -> ModuleView {
    let (turns, is_mirrored) = style.orientation();
    let mut parts = Vec::new();
    if size.can_reset {
        parts.push(size.text.to_string());
    }
    if turns > 0 {
        parts.push(format!("{}°", i32::from(turns) * 90));
    }
    if is_mirrored {
        parts.push("↔".to_owned());
    }
    ModuleView {
        can_reset: !parts.is_empty(),
        summary: parts.join(" · ").into(),
    }
}

fn color_view(colors: Colors, texts: &Texts) -> ModuleView {
    let is_changed = colors != Colors::default();
    let name = preset_of(colors).map_or("setting.custom", |index| PRESETS[index].0);
    ModuleView {
        summary: summary(is_changed, || texts.get(name).to_string()),
        can_reset: is_changed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_colors_change_nothing() {
        assert_eq!(preset_of(Colors::default()), Some(0));
        assert_eq!(preset_of(colors(0.3, 0.0, 0.0, 0.0)), None);
    }

    #[test]
    fn sums_up_the_place() {
        let mut style = Style::default();
        let size = SettingView::default();
        assert!(!place_view(&style, &size).can_reset);
        style.turn();
        style.mirror(false);
        let view = place_view(&style, &size);
        assert_eq!(view.summary, "90° · ↔");
        assert!(view.can_reset);
    }
}
