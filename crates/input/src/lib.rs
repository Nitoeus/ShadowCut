//! Global hotkeys that also work while a game is in front.
//!
//! Only the state of the chosen keys is read. Nothing the user types is stored,
//! and no hook is installed, which anti-cheat software could object to.

mod hotkeys;
mod keys;
mod recorder;

pub use hotkeys::{HotkeyListener, KeyChange};
pub use keys::{KeyState, hotkey_name};
pub use recorder::record_hotkey;
