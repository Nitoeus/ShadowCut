//! Buttons and selections in the color that the user chose, or in that of the
//! game whose folder is open.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

use slint::{Color, ComponentHandle, Image, ModelRc, VecModel};

use crate::app::App;
use crate::clips_page;
use crate::icon_color::main_color;
use crate::ui::{ClipsState, LookState, Theme};
use crate::windows_look;

/// The least contrast to everything that may be behind the color. The norm for
/// small texts is 4.5.
const CONTRAST: f32 = 4.8;
/// The lightest surface of the dark theme and the darkest one of the light theme.
const DARK_SURFACE: u32 = 0x33_3A_44;
const LIGHT_SURFACE: u32 = 0xE1_E6_EC;
const STEPS: u8 = 50;

/// A color for the dark theme, and its shade for the light one.
type Shades = [u32; 2];

/// Stands for the usual color of Windows.
const BLUE: Shades = [0x60_CD_FF, 0x00_67_C0];
/// Teal, green, orange, red, pink and violet, which look equally bright.
const CHOICES: [Shades; 6] = [
    [0x6E_D1_D9, 0x00_82_8A],
    [0x7B_D7_97, 0x1B_7F_45],
    [0xFF_9F_65, 0xB8_53_0A],
    [0xFF_86_86, 0xC4_2B_38],
    [0xFF_8C_D3, 0xB0_35_7F],
    [0xBE_A9_FF, 0x6A_4F_C3],
];

/// The colors of the pictures that were looked at so far.
#[derive(Default)]
pub struct GameColors(RefCell<HashMap<PathBuf, Option<u32>>>);

impl GameColors {
    /// A new picture may have the same path as the old one.
    pub fn forget(&self) {
        self.0.borrow_mut().clear();
    }

    fn of(&self, path: PathBuf, picture: &Image) -> Option<u32> {
        *self.0.borrow_mut().entry(path).or_insert_with(|| {
            let pixels = picture.to_rgb8()?;
            main_color(pixels.as_slice())
        })
    }
}

/// Shows the chosen color, and what else there is. Called whenever the choice or
/// the look of Windows changed.
pub fn show_chosen(app: &App) {
    let theme = app.ui.global::<Theme>();
    let look = app.ui.global::<LookState>();
    let choices: Vec<Shades> = std::iter::once(of_windows()).chain(CHOICES).collect();
    let chosen = usize::try_from(look.get_accent()).unwrap_or_default();
    let [dark, light] = choices.get(chosen).copied().unwrap_or(choices[0]);
    theme.set_accent_dark(shown(dark));
    theme.set_accent_light(shown(light));
    let theme_index = usize::from(!theme.get_dark());
    let colors = choices.iter().map(|shades| shown(shades[theme_index]));
    look.set_accents(ModelRc::from(Rc::new(VecModel::from_iter(colors))));
}

fn of_windows() -> Shades {
    windows_look::accent().map_or(BLUE, |[dark, light]| {
        [readable(dark, DARK_SURFACE), readable(light, LIGHT_SURFACE)]
    })
}

/// Follows the open folder. Called whenever that or its picture changed.
pub fn show(app: &App) {
    let theme = app.ui.global::<Theme>();
    let game = app.ui.global::<ClipsState>().get_game();
    let color = app
        .ui
        .global::<LookState>()
        .get_game_colors()
        .then(|| clips_page::picture_of_game(app, &game))
        .flatten()
        .and_then(|(path, picture)| app.game_colors.of(path, &picture));
    theme.set_has_game_color(color.is_some());
    if let Some(color) = color {
        theme.set_game_color_dark(shown(readable(color, DARK_SURFACE)));
        theme.set_game_color_light(shown(readable(color, LIGHT_SURFACE)));
    }
}

fn shown(color: u32) -> Color {
    Color::from_argb_encoded(0xFF00_0000 | color)
}

/// Moves a color away from the surface until texts in it can be read there.
fn readable(color: u32, surface: u32) -> u32 {
    let target = if luminance(surface) < 0.5 { 255.0 } else { 0.0 };
    (0..=STEPS)
        .map(|step| mix(color, target, f32::from(step) / f32::from(STEPS)))
        .find(|&mixed| contrast(mixed, surface) >= CONTRAST)
        .unwrap_or(color)
}

fn channels(color: u32) -> [f32; 3] {
    [color >> 16, color >> 8, color].map(|channel| (channel & 0xFF) as f32)
}

fn mix(color: u32, target: f32, share: f32) -> u32 {
    channels(color).into_iter().fold(0, |mixed, channel| {
        mixed << 8 | (channel + (target - channel) * share).round() as u32
    })
}

/// The brightness that people see, as WCAG defines it.
fn luminance(color: u32) -> f32 {
    let [red, green, blue] = channels(color).map(|channel| {
        let channel = channel / 255.0;
        if channel <= 0.04045 {
            channel / 12.92
        } else {
            ((channel + 0.055) / 1.055).powf(2.4)
        }
    });
    0.2126 * red + 0.7152 * green + 0.0722 * blue
}

fn contrast(a: u32, b: u32) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_color_becomes_readable() {
        const WHITE: u32 = 0xFF_FF_FF;
        for color in [
            0x00_00_80, 0xFF_00_00, 0xFF_FF_00, 0x7A_4F_20, 0x00_FF_66, 0x40_10_40,
        ] {
            let on_dark = readable(color, DARK_SURFACE);
            assert!(contrast(on_dark, DARK_SURFACE) >= CONTRAST);
            let on_light = readable(color, LIGHT_SURFACE);
            assert!(contrast(on_light, LIGHT_SURFACE) >= CONTRAST);
            // Texts on buttons are white there.
            assert!(contrast(on_light, WHITE) >= CONTRAST);
        }
    }

    #[test]
    fn colors_that_can_be_chosen_are_readable() {
        /// The least contrast of small texts.
        const NORM: f32 = 4.5;
        /// How much of the color the theme leaves in a text.
        const TEXT_SHARE: f32 = 0.84;
        for [dark, light] in CHOICES.into_iter().chain([BLUE]) {
            assert_eq!(readable(dark, DARK_SURFACE), dark, "{dark:06X}");
            // Texts on buttons are white there.
            assert!(contrast(light, 0xFF_FF_FF) >= NORM, "{light:06X}");
            let text = mix(light, 0.0, 1.0 - TEXT_SHARE);
            assert!(contrast(text, LIGHT_SURFACE) >= NORM, "{light:06X}");
        }
    }

    #[test]
    fn readable_colors_stay_as_they_are() {
        assert_eq!(readable(0x60_CD_FF, DARK_SURFACE), 0x60_CD_FF);
        assert_eq!(readable(0x00_40_80, LIGHT_SURFACE), 0x00_40_80);
        assert!((contrast(0, 0xFF_FF_FF) - 21.0).abs() < 0.01);
    }
}
