//! The keys that work in every program.

use shadowcut_config::{Hotkey, HotkeyConfig, MicrophoneMode, Settings};
use shadowcut_i18n::Texts;
use shadowcut_protocol::{Request, Response};
use slint::ComponentHandle;

use super::{change, list};
use crate::app::{App, in_window, with_app};
use crate::key_names::hotkey_name;
use crate::service;
use crate::ui::{HotkeyId, SettingsState};

pub fn connect(app: &App) {
    let state = app.ui.global::<SettingsState>();
    state.on_change_hotkey(|id| with_app(|app| record_hotkey(app, id)));
    state.on_clear_hotkey(|id| {
        with_app(|app| change(app, |settings| set_hotkey(&mut settings.hotkeys, id, None)));
    });
    state.on_remove_talk_key(|index| {
        with_app(|app| {
            change(app, |settings| {
                let keys = &mut settings.hotkeys.microphone;
                if (index as usize) < keys.len() {
                    keys.remove(index as usize);
                }
            });
        });
    });
}

pub fn show(state: &SettingsState, settings: &Settings, texts: &Texts) {
    let hotkeys = &settings.hotkeys;
    let name = |hotkey: Option<Hotkey>| {
        let name = hotkey.map(|hotkey| hotkey_name(hotkey, texts));
        name.unwrap_or_default().into()
    };
    state.set_record_hotkey(name(hotkeys.record));
    state.set_replay_hotkey(name(hotkeys.save_replay));
    state.set_mark_hotkey(name(hotkeys.mark));
    let names = hotkeys.microphone.iter();
    state.set_talk_keys(list(names.map(|&key| hotkey_name(key, texts))));
    state.set_microphone_uses_key(matches!(
        settings.audio.microphone_mode(),
        MicrophoneMode::PushToTalk | MicrophoneMode::Toggle
    ));
}

/// The first key and how many more there are, such as `Right Ctrl +2`.
pub fn short_names(hotkeys: &[Hotkey], texts: &Texts) -> String {
    match hotkeys {
        [] => String::new(),
        [only] => hotkey_name(*only, texts),
        [first, others @ ..] => format!("{} +{}", hotkey_name(*first, texts), others.len()),
    }
}

fn record_hotkey(app: &App, id: HotkeyId) {
    app.ui.global::<SettingsState>().set_waiting(id);
    // Waits for the user, so it must not hold up other requests.
    std::thread::spawn(move || {
        let outcome = service::ask(&Request::RecordHotkey);
        in_window(move |app| {
            app.ui.global::<SettingsState>().set_waiting(HotkeyId::None);
            match outcome {
                Ok(Response::Hotkey(Some(hotkey))) => change(app, |settings| {
                    set_hotkey(&mut settings.hotkeys, id, Some(hotkey));
                }),
                Err(failure) => {
                    let reason = failure.text(&app.texts());
                    app.toasts.problem(app, "settings.failed", &reason);
                }
                _ => {}
            }
        });
    });
}

/// A key can only do one thing, so it is taken away from its old action. Only
/// talking can have several keys, so a new one is added to them.
fn set_hotkey(hotkeys: &mut HotkeyConfig, id: HotkeyId, hotkey: Option<Hotkey>) {
    for other in [
        &mut hotkeys.record,
        &mut hotkeys.save_replay,
        &mut hotkeys.mark,
    ] {
        if *other == hotkey {
            *other = None;
        }
    }
    hotkeys.microphone.retain(|key| Some(*key) != hotkey);
    match id {
        HotkeyId::Record => hotkeys.record = hotkey,
        HotkeyId::Replay => hotkeys.save_replay = hotkey,
        HotkeyId::Microphone => hotkeys.microphone.extend(hotkey),
        HotkeyId::Mark => hotkeys.mark = hotkey,
        HotkeyId::None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_taken_away_from_its_old_action() {
        let mut hotkeys = HotkeyConfig::default();
        let key = hotkeys.record;
        set_hotkey(&mut hotkeys, HotkeyId::Replay, key);
        assert_eq!(hotkeys.record, None);
        assert_eq!(hotkeys.save_replay, key);
        assert_eq!(hotkeys.microphone.len(), 1);
        set_hotkey(&mut hotkeys, HotkeyId::Mark, key);
        assert_eq!((hotkeys.save_replay, hotkeys.mark), (None, key));
    }

    #[test]
    fn talking_can_have_several_keys() {
        let mut hotkeys = HotkeyConfig::default();
        let first = hotkeys.microphone[0];
        let mark = hotkeys.mark;
        set_hotkey(&mut hotkeys, HotkeyId::Microphone, mark);
        assert_eq!(hotkeys.mark, None);
        assert_eq!(hotkeys.microphone, [first, mark.unwrap()]);
        let texts = Texts::new(shadowcut_i18n::Language::Turkish);
        assert_eq!(short_names(&hotkeys.microphone, &texts), "Sağ Ctrl +1");
        // The same key again changes nothing.
        set_hotkey(&mut hotkeys, HotkeyId::Microphone, mark);
        assert_eq!(hotkeys.microphone.len(), 2);
        set_hotkey(&mut hotkeys, HotkeyId::Record, mark);
        assert_eq!(hotkeys.microphone, [first]);
    }
}
