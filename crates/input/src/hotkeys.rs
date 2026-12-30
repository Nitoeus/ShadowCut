use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use shadowcut_config::Hotkey;

use crate::keys::{KeyState, Keyboard, is_alt_gr, is_modifier, with_modifiers};

/// Short enough to catch every key press, and still nearly free.
const POLL_INTERVAL: Duration = Duration::from_millis(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyChange {
    Pressed,
    Released,
}

/// Watches a set of hotkeys on its own thread until dropped.
///
/// `T` names what a hotkey does.
pub struct HotkeyListener<T> {
    watched: Arc<Mutex<Vec<Watched<T>>>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl<T: Copy + PartialEq + Send + 'static> HotkeyListener<T> {
    pub fn start(mut on_change: impl FnMut(T, KeyChange) + Send + 'static) -> Self {
        let watched = Arc::new(Mutex::new(Vec::<Watched<T>>::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let (shared, stopped) = (Arc::clone(&watched), Arc::clone(&stop));
        let thread = std::thread::spawn(move || {
            while !stopped.load(Ordering::Relaxed) {
                let changes = update_all(
                    &mut shared.lock().unwrap_or_else(PoisonError::into_inner),
                    &Keyboard,
                );
                for (action, change) in changes {
                    on_change(action, change);
                }
                std::thread::sleep(POLL_INTERVAL);
            }
        });
        Self {
            watched,
            stop,
            thread: Some(thread),
        }
    }

    /// Replaces all hotkeys. An empty list pauses the listener.
    pub fn watch(&self, hotkeys: impl IntoIterator<Item = (T, Hotkey, bool)>) {
        let mut watched = self.watched.lock().unwrap_or_else(PoisonError::into_inner);
        replace_all(&mut watched, hotkeys);
    }
}

impl<T> Drop for HotkeyListener<T> {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            // A panic was already reported by the thread itself.
            let _ = thread.join();
        }
    }
}

/// Hotkeys that stay keep their state. New settings may arrive while somebody
/// holds a key to talk.
fn replace_all<T: Copy + PartialEq>(
    watched: &mut Vec<Watched<T>>,
    hotkeys: impl IntoIterator<Item = (T, Hotkey, bool)>,
) {
    let mut old = std::mem::take(watched);
    for (action, hotkey, any_modifiers) in hotkeys {
        let new = Watched::new(action, hotkey, any_modifiers);
        let known = old.iter().position(|old| old.is_same(&new));
        watched.push(known.map_or(new, |index| Watched {
            is_retired: false,
            ..old.swap_remove(index)
        }));
    }
    // What a held key has started still has to end when it is released.
    old.retain(|hotkey| hotkey.is_active);
    watched.extend(old.into_iter().map(|hotkey| Watched {
        is_retired: true,
        ..hotkey
    }));
}

/// Several hotkeys may do the same. It only ends when none of them is held.
fn update_all<T: Copy + PartialEq>(
    watched: &mut Vec<Watched<T>>,
    keys: &impl KeyState,
) -> Vec<(T, KeyChange)> {
    let mut changes: Vec<_> = watched
        .iter_mut()
        .filter_map(|watched| Some((watched.action, watched.update(keys)?)))
        .collect();
    changes.retain(|(action, change)| {
        *change == KeyChange::Pressed
            || !watched
                .iter()
                .any(|other| other.is_active && other.action == *action)
    });
    watched.retain(|hotkey| hotkey.is_active || !hotkey.is_retired);
    changes
}

struct Watched<T> {
    action: T,
    hotkey: Hotkey,
    /// Push-to-talk has to work while the player holds Shift to run.
    any_modifiers: bool,
    was_down: bool,
    is_active: bool,
    /// No longer wanted, but its key is still held.
    is_retired: bool,
}

impl<T: PartialEq> Watched<T> {
    fn new(action: T, hotkey: Hotkey, any_modifiers: bool) -> Self {
        Self {
            action,
            hotkey,
            any_modifiers,
            // A key that is already held must not trigger anything.
            was_down: true,
            is_active: false,
            is_retired: false,
        }
    }

    fn is_same(&self, other: &Self) -> bool {
        (&self.action, self.hotkey, self.any_modifiers)
            == (&other.action, other.hotkey, other.any_modifiers)
    }

    fn update(&mut self, keys: &impl KeyState) -> Option<KeyChange> {
        let is_down = keys.is_down(self.hotkey.key);
        let was_down = std::mem::replace(&mut self.was_down, is_down);
        if is_down && !was_down && self.modifiers_match(keys) {
            self.is_active = true;
            return Some(KeyChange::Pressed);
        }
        if !is_down && std::mem::take(&mut self.is_active) {
            return Some(KeyChange::Released);
        }
        None
    }

    fn modifiers_match(&self, keys: &impl KeyState) -> bool {
        if self.any_modifiers || is_modifier(self.hotkey.key) {
            return true;
        }
        let held = with_modifiers(keys, self.hotkey.key);
        // Older versions stored hotkeys chosen with AltGr as Ctrl and Alt.
        let with_ctrl = Hotkey { ctrl: true, ..held };
        held == self.hotkey || is_alt_gr(keys) && with_ctrl == self.hotkey
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::tests::{ALT_GR, Held};

    const F8: u16 = 0x77;
    const V: u16 = 0x56;
    const ALT: u16 = 0x12;
    const CTRL: u16 = 0x11;
    const SHIFT: u16 = 0x10;

    fn watched(any_modifiers: bool) -> Watched<()> {
        let hotkey = Hotkey {
            key: F8,
            alt: !any_modifiers,
            ..Hotkey::default()
        };
        Watched {
            was_down: false,
            ..Watched::new((), hotkey, any_modifiers)
        }
    }

    fn changes(watched: &mut Watched<()>, steps: &[&[u16]]) -> Vec<Option<KeyChange>> {
        steps
            .iter()
            .map(|held| watched.update(&Held(held.to_vec())))
            .collect()
    }

    #[test]
    fn reports_one_press_and_one_release() {
        let steps: [&[u16]; 5] = [&[ALT], &[ALT, F8], &[ALT, F8], &[ALT], &[]];
        assert_eq!(
            changes(&mut watched(false), &steps),
            [
                None,
                Some(KeyChange::Pressed),
                None,
                Some(KeyChange::Released),
                None
            ]
        );
    }

    #[test]
    fn needs_exactly_the_chosen_modifiers() {
        let steps: [&[u16]; 4] = [&[F8], &[], &[ALT, SHIFT, F8], &[]];
        assert_eq!(changes(&mut watched(false), &steps), [None; 4]);
    }

    #[test]
    fn alt_gr_works_like_alt() {
        let with_f8 = [&ALT_GR[..], &[F8]].concat();
        let steps: [&[u16]; 3] = [&ALT_GR, &with_f8, &[]];
        let expected = [None, Some(KeyChange::Pressed), Some(KeyChange::Released)];
        assert_eq!(changes(&mut watched(false), &steps), expected);
        // As stored by older versions.
        let mut stored = watched(false);
        stored.hotkey.ctrl = true;
        assert_eq!(changes(&mut stored, &steps), expected);
        let steps: [&[u16]; 2] = [&[CTRL, ALT], &[CTRL, ALT, F8]];
        assert_eq!(changes(&mut watched(false), &steps), [None; 2]);
    }

    #[test]
    fn new_settings_do_not_interrupt_talking() {
        let hotkey = |key| Hotkey {
            key,
            ..Hotkey::default()
        };
        let held = |keys: &[u16]| Held(keys.to_vec());
        let mut talking = vec![watched(true)];
        update_all(&mut talking, &held(&[F8]));
        // Another key is added, and the one that is held stays.
        replace_all(
            &mut talking,
            [((), hotkey(V), true), ((), hotkey(F8), true)],
        );
        assert_eq!(update_all(&mut talking, &held(&[F8])), []);
        let released = [((), KeyChange::Released)];
        assert_eq!(update_all(&mut talking, &held(&[])), released);
        assert_eq!(talking.len(), 2);

        // Without that key, it still ends what it has started, but no more.
        update_all(&mut talking, &held(&[F8]));
        replace_all(&mut talking, [((), hotkey(V), true)]);
        assert_eq!(update_all(&mut talking, &held(&[F8])), []);
        assert_eq!(update_all(&mut talking, &held(&[])), released);
        assert_eq!(update_all(&mut talking, &held(&[F8])), []);
        assert_eq!(talking.len(), 1);
    }

    #[test]
    fn a_key_that_is_already_held_starts_nothing() {
        let mut keys = Vec::new();
        replace_all(&mut keys, [((), watched(true).hotkey, true)]);
        assert_eq!(update_all(&mut keys, &Held(vec![F8])), []);
        assert_eq!(update_all(&mut keys, &Held(vec![])), []);
        let pressed = [((), KeyChange::Pressed)];
        assert_eq!(update_all(&mut keys, &Held(vec![F8])), pressed);
    }

    #[test]
    fn the_last_of_several_keys_ends_it() {
        let mut both = vec![watched(true), watched(true)];
        both[1].hotkey.key = V;
        let steps: [&[u16]; 5] = [&[F8], &[F8, V], &[V], &[], &[V]];
        let changes = steps.map(|held| update_all(&mut both, &Held(held.to_vec())));
        assert_eq!(
            changes,
            [
                vec![((), KeyChange::Pressed)],
                vec![((), KeyChange::Pressed)],
                vec![],
                vec![((), KeyChange::Released)],
                vec![((), KeyChange::Pressed)],
            ]
        );
    }

    #[test]
    fn push_to_talk_ignores_other_keys() {
        let steps: [&[u16]; 3] = [&[SHIFT], &[SHIFT, F8], &[SHIFT]];
        assert_eq!(
            changes(&mut watched(true), &steps),
            [None, Some(KeyChange::Pressed), Some(KeyChange::Released)]
        );
    }
}
