use shadowcut_config::Hotkey;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyNameTextW, MAPVK_VK_TO_VSC_EX, MapVirtualKeyW, VK_CONTROL, VK_LCONTROL,
    VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MBUTTON, VK_MENU, VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN,
    VK_SHIFT, VK_XBUTTON1, VK_XBUTTON2,
};

pub(crate) const LEFT_CTRL: u16 = VK_LCONTROL.0;
pub(crate) const RIGHT_ALT: u16 = VK_RMENU.0;

/// Tells whether keys are held down, so the logic can be tested without them.
pub trait KeyState {
    fn is_down(&self, key: u16) -> bool;
}

/// The real keyboard and mouse.
pub(crate) struct Keyboard;

impl KeyState for Keyboard {
    fn is_down(&self, key: u16) -> bool {
        // The highest bit, which makes the number negative, means "held down".
        unsafe { GetAsyncKeyState(i32::from(key)) < 0 }
    }
}

/// Modifiers by themselves, such as the right Ctrl key.
pub(crate) fn is_modifier(key: u16) -> bool {
    [
        VK_SHIFT,
        VK_CONTROL,
        VK_MENU,
        VK_LSHIFT,
        VK_RSHIFT,
        VK_LCONTROL,
        VK_RCONTROL,
        VK_LMENU,
        VK_RMENU,
        VK_LWIN,
        VK_RWIN,
    ]
    .iter()
    .any(|modifier| modifier.0 == key)
}

/// Many keyboards have AltGr in place of the right Alt key, such as Turkish and
/// German ones. Windows reports that the left Ctrl key is held together with it.
pub(crate) fn is_alt_gr(keys: &impl KeyState) -> bool {
    keys.is_down(RIGHT_ALT) && keys.is_down(LEFT_CTRL)
}

/// The modifiers held right now, combined with `key`. AltGr only counts as Alt.
pub(crate) fn with_modifiers(keys: &impl KeyState, key: u16) -> Hotkey {
    let ctrl = if is_alt_gr(keys) {
        VK_RCONTROL
    } else {
        VK_CONTROL
    };
    Hotkey {
        key,
        ctrl: keys.is_down(ctrl.0),
        alt: keys.is_down(VK_MENU.0),
        shift: keys.is_down(VK_SHIFT.0),
    }
}

/// Describes a hotkey the way it is printed on the keyboard, such as `Alt + F8`.
pub fn hotkey_name(hotkey: Hotkey) -> String {
    let mut parts = Vec::new();
    for (held, name) in [
        (hotkey.ctrl, "Ctrl"),
        (hotkey.alt, "Alt"),
        (hotkey.shift, "Shift"),
    ] {
        if held {
            parts.push(name.to_owned());
        }
    }
    parts.push(key_name(hotkey.key));
    parts.join(" + ")
}

fn key_name(key: u16) -> String {
    const FIRST_F_KEY: u16 = 0x70;
    const LAST_F_KEY: u16 = 0x87;
    if (FIRST_F_KEY..=LAST_F_KEY).contains(&key) {
        return format!("F{}", key - FIRST_F_KEY + 1);
    }
    if key == VK_MBUTTON.0 {
        return "Mouse 3".to_owned();
    }
    if key == VK_XBUTTON1.0 {
        return "Mouse 4".to_owned();
    }
    if key == VK_XBUTTON2.0 {
        return "Mouse 5".to_owned();
    }
    windows_key_name(key).unwrap_or_else(|| format!("0x{key:02X}"))
}

/// Asks Windows, which knows the user's keyboard layout and language.
fn windows_key_name(key: u16) -> Option<String> {
    const EXTENDED: u32 = 0xE000;
    const EXTENDED_FLAG: u32 = 1 << 24;
    let code = unsafe { MapVirtualKeyW(u32::from(key), MAPVK_VK_TO_VSC_EX) };
    if code == 0 {
        return None;
    }
    let is_extended = code & 0xFF00 == EXTENDED || is_navigation_key(key);
    let flags = (code & 0xFF) << 16 | if is_extended { EXTENDED_FLAG } else { 0 };
    let mut name = [0u16; 64];
    let length = unsafe { GetKeyNameTextW(flags as i32, &mut name) };
    (length > 0).then(|| String::from_utf16_lossy(&name[..length as usize]))
}

/// Without this, Windows names these keys after the number pad.
fn is_navigation_key(key: u16) -> bool {
    const PAGE_UP: u16 = 0x21;
    const DOWN: u16 = 0x28;
    const INSERT: u16 = 0x2D;
    const DELETE: u16 = 0x2E;
    (PAGE_UP..=DOWN).contains(&key) || key == INSERT || key == DELETE
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// What Windows reports for AltGr.
    pub const ALT_GR: [u16; 4] = [VK_CONTROL.0, LEFT_CTRL, VK_MENU.0, RIGHT_ALT];

    /// Keys that a test holds down.
    #[derive(Default)]
    pub struct Held(pub Vec<u16>);

    impl KeyState for Held {
        fn is_down(&self, key: u16) -> bool {
            self.0.contains(&key)
        }
    }

    #[test]
    fn names_hotkeys_in_a_fixed_order() {
        let hotkey = Hotkey {
            key: 0x77,
            ctrl: true,
            alt: true,
            shift: false,
        };
        assert_eq!(hotkey_name(hotkey), "Ctrl + Alt + F8");
        assert_eq!(key_name(VK_XBUTTON2.0), "Mouse 5");
    }

    #[test]
    fn reads_the_held_modifiers() {
        let held = Held(vec![VK_MENU.0, VK_SHIFT.0]);
        let hotkey = with_modifiers(&held, 0x41);
        assert_eq!((hotkey.ctrl, hotkey.alt, hotkey.shift), (false, true, true));
    }

    #[test]
    fn alt_gr_is_alt_without_ctrl() {
        let modifiers = |held: Vec<u16>| {
            let hotkey = with_modifiers(&Held(held), 0x41);
            (hotkey.ctrl, hotkey.alt)
        };
        assert_eq!(modifiers(ALT_GR.to_vec()), (false, true));
        // The right Ctrl key is never reported by itself.
        let with_ctrl = [&ALT_GR[..], &[VK_RCONTROL.0]].concat();
        assert_eq!(modifiers(with_ctrl), (true, true));
        let left = vec![VK_CONTROL.0, LEFT_CTRL, VK_MENU.0, VK_LMENU.0];
        assert_eq!(modifiers(left), (true, true));
    }
}
