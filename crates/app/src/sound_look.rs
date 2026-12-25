//! Which color a sound has.

use shadowcut_config::AppColors;
use shadowcut_i18n::{Language, Texts};
use slint::Color;

use crate::ui::SoundKind;

/// Colors that people know from the apps themselves, by program name.
const BRANDS: [(&str, u32); 19] = [
    ("discord", 0x5865F2),
    ("discordcanary", 0x5865F2),
    ("discordptb", 0x5865F2),
    ("spotify", 0x1DB954),
    ("brave", 0xFB542B),
    ("chrome", 0x4285F4),
    ("firefox", 0xFF7139),
    ("msedge", 0x0C9FB5),
    ("opera", 0xFF1B2D),
    ("steam", 0x66C0F4),
    ("steamwebhelper", 0x66C0F4),
    ("teams", 0x6264A7),
    ("ms-teams", 0x6264A7),
    ("telegram", 0x26A5E4),
    ("whatsapp", 0x25D366),
    ("vlc", 0xFF8800),
    ("zoom", 0x0B5CFF),
    ("skype", 0x00AFF0),
    ("ts3client_win64", 0x2580C3),
];

/// For apps whose icon is gray or was never seen. Each keeps its color, because
/// it follows from the name.
const OTHER_APPS: [u32; 8] = [
    0xE0569B, 0x3FA7D6, 0xF2785C, 0x9B6BE0, 0x2BB5A8, 0xD6B23F, 0x6C8CF0, 0xC56BC9,
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SoundLook {
    pub kind: SoundKind,
    /// Only used for apps.
    pub brand: Color,
}

impl SoundLook {
    /// Music looks the same, whatever its file is called.
    pub fn music() -> Self {
        Self {
            kind: SoundKind::Music,
            brand: Color::default(),
        }
    }

    /// Reads the names of the tracks, which are in the language of the recording.
    pub fn of_all(names: &[Option<String>], learned: &AppColors) -> Vec<Self> {
        let known: Vec<_> = Language::ALL
            .into_iter()
            .map(Texts::new)
            .flat_map(|texts| {
                [
                    (texts.get("audio.game"), SoundKind::Game),
                    (texts.get("editor.all_sounds"), SoundKind::Game),
                    (texts.get("audio.others"), SoundKind::Others),
                    (texts.get("audio.microphone"), SoundKind::Microphone),
                ]
            })
            .collect();
        names
            .iter()
            .enumerate()
            .map(|(index, name)| {
                let name = name.clone().unwrap_or_else(|| index.to_string());
                let kind = known.iter().find(|(text, _)| *text == name);
                Self {
                    kind: kind.map_or(SoundKind::App, |&(_, kind)| kind),
                    brand: brand(&name, learned),
                }
            })
            .collect()
    }
}

/// The color of an app. `learned` has those of icons, by lowercase name.
pub fn brand(app: &str, learned: &AppColors) -> Color {
    let app = app.to_lowercase();
    let rgb = known_brand(&app)
        .or_else(|| learned.get(&app).copied())
        .unwrap_or_else(|| OTHER_APPS[place(&app)]);
    Color::from_argb_encoded(0xFF00_0000 | rgb)
}

/// Whether the color of an app needs no icon. `app` is lowercase.
pub fn is_known_brand(app: &str) -> bool {
    known_brand(app).is_some()
}

fn known_brand(app: &str) -> Option<u32> {
    let known = BRANDS.iter().find(|(name, _)| *name == app);
    known.map(|&(_, rgb)| rgb)
}

/// The same for the same name in every version of the program.
fn place(app: &str) -> usize {
    let sum = app
        .bytes()
        .fold(0_u32, |sum, byte| sum.wrapping_mul(31) + u32::from(byte));
    sum as usize % OTHER_APPS.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_tracks_in_every_language() {
        let names = ["Game", "Oyun", "Mikrofon", "Microphone", "Discord"];
        let looks = SoundLook::of_all(&names.map(|name| Some(name.to_owned())), &AppColors::new());
        let kinds: Vec<_> = looks.iter().map(|look| look.kind).collect();
        assert_eq!(
            kinds,
            [
                SoundKind::Game,
                SoundKind::Game,
                SoundKind::Microphone,
                SoundKind::Microphone,
                SoundKind::App,
            ]
        );
        assert_eq!(looks[4].brand, Color::from_rgb_u8(0x58, 0x65, 0xF2));
    }

    #[test]
    fn keeps_the_color_of_an_unknown_app() {
        let learned = AppColors::new();
        assert_eq!(brand("SomeGame", &learned), brand("somegame", &learned));
        assert_eq!(SoundLook::of_all(&[None], &learned).len(), 1);
    }

    #[test]
    fn uses_the_color_of_the_icon() {
        let learned = AppColors::from([
            ("somegame".to_owned(), 0x102030),
            ("discord".to_owned(), 0x102030),
        ]);
        assert_eq!(
            brand("SomeGame", &learned),
            Color::from_rgb_u8(0x10, 0x20, 0x30)
        );
        // What people know from the app itself is better than any guess.
        assert_ne!(brand("Discord", &learned), brand("SomeGame", &learned));
    }
}
