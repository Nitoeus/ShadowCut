//! What keys are called in the language of the window. Windows follows the
//! keyboard layout instead, and confuses some keys, such as Pause and Num Lock.

use shadowcut_config::Hotkey;
use shadowcut_i18n::Texts;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    VIRTUAL_KEY, VK_ADD, VK_APPS, VK_BACK, VK_CAPITAL, VK_DECIMAL, VK_DELETE, VK_DIVIDE, VK_DOWN,
    VK_END, VK_HOME, VK_INSERT, VK_LCONTROL, VK_LEFT, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MBUTTON,
    VK_MULTIPLY, VK_NEXT, VK_NUMLOCK, VK_NUMPAD0, VK_NUMPAD9, VK_PAUSE, VK_PRIOR, VK_RCONTROL,
    VK_RETURN, VK_RIGHT, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SCROLL, VK_SNAPSHOT, VK_SPACE,
    VK_SUBTRACT, VK_TAB, VK_UP, VK_XBUTTON1, VK_XBUTTON2,
};

/// Keys that have another name in every language, with their texts.
const TRANSLATED: [(VIRTUAL_KEY, &str); 14] = [
    (VK_LCONTROL, "key.left_ctrl"),
    (VK_RCONTROL, "key.right_ctrl"),
    (VK_LSHIFT, "key.left_shift"),
    (VK_RSHIFT, "key.right_shift"),
    (VK_LMENU, "key.left_alt"),
    (VK_RMENU, "key.right_alt"),
    (VK_LWIN, "key.left_windows"),
    (VK_RWIN, "key.right_windows"),
    (VK_SPACE, "key.space"),
    (VK_LEFT, "key.left"),
    (VK_RIGHT, "key.right"),
    (VK_UP, "key.up"),
    (VK_DOWN, "key.down"),
    (VK_APPS, "key.menu"),
];

/// What is printed on the others, also on Turkish keyboards.
const PRINTED: [(VIRTUAL_KEY, &str); 19] = [
    (VK_BACK, "Backspace"),
    (VK_TAB, "Tab"),
    (VK_RETURN, "Enter"),
    (VK_PAUSE, "Pause"),
    (VK_CAPITAL, "Caps Lock"),
    (VK_PRIOR, "Page Up"),
    (VK_NEXT, "Page Down"),
    (VK_END, "End"),
    (VK_HOME, "Home"),
    (VK_SNAPSHOT, "Print Screen"),
    (VK_INSERT, "Insert"),
    (VK_DELETE, "Delete"),
    (VK_MULTIPLY, "Num *"),
    (VK_ADD, "Num +"),
    (VK_SUBTRACT, "Num -"),
    (VK_DECIMAL, "Num Del"),
    (VK_DIVIDE, "Num /"),
    (VK_NUMLOCK, "Num Lock"),
    (VK_SCROLL, "Scroll Lock"),
];

const MOUSE_BUTTONS: [(VIRTUAL_KEY, &str); 3] =
    [(VK_MBUTTON, "3"), (VK_XBUTTON1, "4"), (VK_XBUTTON2, "5")];

/// Describes a hotkey, such as `Alt + Space`.
pub fn hotkey_name(hotkey: Hotkey, texts: &Texts) -> String {
    let name = shadowcut_input::hotkey_name(hotkey);
    let Some(key) = key_name(hotkey.key, texts) else {
        return name;
    };
    let alone = shadowcut_input::hotkey_name(Hotkey {
        key: hotkey.key,
        ..Hotkey::default()
    });
    // The keys that are held with it are in front, and called the same everywhere.
    let held = name.strip_suffix(&alone).unwrap_or_default();
    format!("{held}{key}")
}

/// Letters and signs are left to Windows, which knows the keyboard layout.
fn key_name(key: u16, texts: &Texts) -> Option<String> {
    let find = |names: &[(VIRTUAL_KEY, &'static str)]| {
        let known = names.iter().find(|(known, _)| known.0 == key);
        known.map(|&(_, name)| name)
    };
    if let Some(text) = find(&TRANSLATED) {
        return Some(texts.get(text));
    }
    if let Some(button) = find(&MOUSE_BUTTONS) {
        return Some(texts.with("key.mouse", "number", button));
    }
    if (VK_NUMPAD0.0..=VK_NUMPAD9.0).contains(&key) {
        return Some(format!("Num {}", key - VK_NUMPAD0.0));
    }
    find(&PRINTED).map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use shadowcut_i18n::Language;
    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_F8, VK_NUMPAD5};

    use super::*;

    fn name(language: Language, key: VIRTUAL_KEY) -> String {
        let hotkey = Hotkey {
            key: key.0,
            ..Hotkey::default()
        };
        hotkey_name(hotkey, &Texts::new(language))
    }

    #[test]
    fn names_keys_in_the_language_of_the_window() {
        for (key, english, turkish) in [
            (VK_RCONTROL, "Right Ctrl", "Sağ Ctrl"),
            (VK_LSHIFT, "Left Shift", "Sol Shift"),
            (VK_RMENU, "Right Alt", "AltGr"),
            (VK_SPACE, "Space", "Boşluk"),
            (VK_UP, "Up arrow", "Yukarı ok"),
            (VK_XBUTTON1, "Mouse 4", "Fare 4"),
        ] {
            assert_eq!(name(Language::English, key), english);
            assert_eq!(name(Language::Turkish, key), turkish);
        }
    }

    #[test]
    fn some_keys_have_the_same_name_everywhere() {
        for (key, expected) in [
            (VK_RETURN, "Enter"),
            (VK_NUMPAD5, "Num 5"),
            (VK_PAUSE, "Pause"),
            (VK_NUMLOCK, "Num Lock"),
            (VK_F8, "F8"),
        ] {
            for language in Language::ALL {
                assert_eq!(name(language, key), expected);
            }
        }
    }

    #[test]
    fn keeps_the_keys_that_are_held_with_it() {
        let texts = Texts::new(Language::Turkish);
        let mut hotkey = Hotkey {
            key: VK_SPACE.0,
            ctrl: true,
            alt: true,
            shift: true,
        };
        assert_eq!(hotkey_name(hotkey, &texts), "Ctrl + Alt + Shift + Boşluk");
        hotkey.key = VK_F8.0;
        assert_eq!(hotkey_name(hotkey, &texts), "Ctrl + Alt + Shift + F8");
    }
}
