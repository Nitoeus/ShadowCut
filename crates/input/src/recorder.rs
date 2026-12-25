use std::time::{Duration, Instant};

use shadowcut_config::Hotkey;

use crate::keys::{KeyState, Keyboard, is_modifier, with_modifiers};

const POLL_INTERVAL: Duration = Duration::from_millis(10);
const ESCAPE: u16 = 0x1B;
/// Starts after the left and right mouse buttons, which the user needs.
const FIRST_KEY: u16 = 0x04;
const LAST_KEY: u16 = 0xFE;
/// Generic codes that Windows reports along with the left or right key.
const GENERIC_MODIFIERS: [u16; 3] = [0x10, 0x11, 0x12];

/// Waits for the user to press a new hotkey. Returns `None` after Escape or
/// when nothing was pressed in time.
pub fn record_hotkey(patience: Duration) -> Option<Hotkey> {
    let started = Instant::now();
    let mut recorder = Recorder::new(&Keyboard);
    while started.elapsed() < patience {
        if let Some(outcome) = recorder.update(&Keyboard) {
            return outcome;
        }
        std::thread::sleep(POLL_INTERVAL);
    }
    None
}

struct Recorder {
    /// Keys that were already held, such as the Enter that started this.
    ignored: Vec<u16>,
    /// A modifier that becomes the hotkey itself if it is released alone.
    modifier: Option<u16>,
}

impl Recorder {
    fn new(keys: &impl KeyState) -> Self {
        Self {
            ignored: held(keys).collect(),
            modifier: None,
        }
    }

    /// Returns the result once there is one. The inner `None` means cancelled.
    fn update(&mut self, keys: &impl KeyState) -> Option<Option<Hotkey>> {
        self.ignored.retain(|&key| keys.is_down(key));
        let pressed = |wanted: fn(u16) -> bool| {
            held(keys).find(|key| wanted(*key) && !self.ignored.contains(key))
        };
        if let Some(key) = pressed(|key| !is_modifier(key)) {
            return Some((key != ESCAPE).then(|| with_modifiers(keys, key)));
        }
        match pressed(is_modifier) {
            Some(key) => {
                self.modifier.get_or_insert(key);
                None
            }
            None => self.modifier.take().map(|key| {
                Some(Hotkey {
                    key,
                    ..Hotkey::default()
                })
            }),
        }
    }
}

fn held(keys: &impl KeyState) -> impl Iterator<Item = u16> {
    (FIRST_KEY..=LAST_KEY).filter(|key| !GENERIC_MODIFIERS.contains(key) && keys.is_down(*key))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::tests::Held;

    const ENTER: u16 = 0x0D;
    const F8: u16 = 0x77;
    const ALT: u16 = 0x12;
    const LEFT_ALT: u16 = 0xA4;
    const RIGHT_CTRL: u16 = 0xA3;
    const CTRL: u16 = 0x11;

    fn record(steps: &[&[u16]]) -> Option<Option<Hotkey>> {
        let mut recorder = Recorder::new(&Held(steps[0].to_vec()));
        steps[1..]
            .iter()
            .find_map(|held| recorder.update(&Held(held.to_vec())))
    }

    #[test]
    fn records_a_key_with_its_modifiers() {
        let hotkey = record(&[
            &[ENTER],
            &[ENTER],
            &[],
            &[ALT, LEFT_ALT],
            &[ALT, LEFT_ALT, F8],
        ]);
        let expected = Hotkey {
            key: F8,
            alt: true,
            ..Hotkey::default()
        };
        assert_eq!(hotkey, Some(Some(expected)));
    }

    #[test]
    fn records_a_modifier_that_is_pressed_alone() {
        let hotkey = record(&[&[], &[CTRL, RIGHT_CTRL], &[]]);
        let expected = Hotkey {
            key: RIGHT_CTRL,
            ..Hotkey::default()
        };
        assert_eq!(hotkey, Some(Some(expected)));
    }

    #[test]
    fn escape_cancels() {
        assert_eq!(record(&[&[], &[ESCAPE]]), Some(None));
        assert_eq!(record(&[&[], &[]]), None);
    }
}
