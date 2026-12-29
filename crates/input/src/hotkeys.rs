use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use shadowcut_config::Hotkey;

use crate::keys::{KeyState, Keyboard, is_modifier, with_modifiers};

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
        *self.watched.lock().unwrap_or_else(PoisonError::into_inner) = hotkeys
            .into_iter()
            .map(|(action, hotkey, any_modifiers)| Watched {
                action,
                hotkey,
                any_modifiers,
                // A key that is already held must not trigger anything.
                was_down: true,
                is_active: false,
            })
            .collect();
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

/// Several hotkeys may do the same. It only ends when none of them is held.
fn update_all<T: Copy + PartialEq>(
    watched: &mut [Watched<T>],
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
    changes
}

struct Watched<T> {
    action: T,
    hotkey: Hotkey,
    /// Push-to-talk has to work while the player holds Shift to run.
    any_modifiers: bool,
    was_down: bool,
    is_active: bool,
}

impl<T> Watched<T> {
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
        self.any_modifiers
            || is_modifier(self.hotkey.key)
            || with_modifiers(keys, self.hotkey.key) == self.hotkey
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::tests::Held;

    const F8: u16 = 0x77;
    const ALT: u16 = 0x12;
    const SHIFT: u16 = 0x10;

    fn watched(any_modifiers: bool) -> Watched<()> {
        Watched {
            action: (),
            hotkey: Hotkey {
                key: F8,
                alt: !any_modifiers,
                ..Hotkey::default()
            },
            any_modifiers,
            was_down: false,
            is_active: false,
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
    fn the_last_of_several_keys_ends_it() {
        const V: u16 = 0x56;
        let mut both = [watched(true), watched(true)];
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
