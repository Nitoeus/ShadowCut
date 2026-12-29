use std::rc::Rc;

use shadowcut_config::{
    AppColors, AudioConfig, Hotkey, HotkeyConfig, MicrophoneMode, Settings, TrackId,
};
use shadowcut_i18n::Texts;
use shadowcut_input::hotkey_name;
use shadowcut_protocol::{Request, Response};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::app::{App, in_window, with_app};
use crate::app_colors;
use crate::choices::{Choices, Entry};
use crate::microphones;
use crate::service;
use crate::shell;
use crate::sound_look::brand;
use crate::ui::{Choice, ChoiceId, HotkeyId, SettingsState, SoundKind, ToggleId, TrackRow};

pub fn connect(app: &App) {
    let state = app.ui.global::<SettingsState>();
    state.set_app_version(env!("CARGO_PKG_VERSION").into());
    state.on_choose(|id, index| with_app(|app| choose(app, id, index)));
    state.on_toggle(|id, on| with_app(|app| change(app, |settings| toggle(settings, id, on))));
    state.on_set_replay_length(|seconds| {
        with_app(|app| {
            change(app, |settings| {
                settings.replay.seconds = seconds.max(0) as u32;
            });
        });
    });
    state.on_add_app(|name| {
        with_app(|app| change(app, |settings| settings.audio.apps.push(name.into())));
    });
    state.on_remove_app(|name| {
        with_app(|app| {
            change(app, |settings| {
                settings.audio.apps.retain(|app| name != *app);
            });
        });
    });
    state.on_move_track(|from, to| {
        with_app(|app| {
            change(app, |settings| {
                settings.audio.move_track(from as usize, to as usize);
            });
        });
    });
    state.on_find_apps(|| with_app(find_apps));
    state.on_find_microphones(|| with_app(microphones::find));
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
    state.on_change_folder(|| with_app(pick_folder));
    state.on_quit_everything(|| {
        with_app(|app| {
            app.service.send(Request::Quit, |_, _| {
                // Fails only if the window is already closing.
                let _ = slint::quit_event_loop();
            });
        });
    });
}

/// Gets the settings that the service really uses.
pub fn load(app: &App) {
    app.service.send(Request::Displays, |app, outcome| {
        if let Ok(Response::Displays(displays)) = outcome {
            app.displays.replace(displays);
        }
    });
    app.service.send(Request::Settings, |app, outcome| {
        if let Ok(Response::Settings(settings)) = outcome {
            app.settings.replace(*settings);
            app.update_language();
            show(app);
            learn_colors(app);
        }
    });
    microphones::find(app);
    find_apps(app);
}

/// Apps can only be learned while they run, so this is tried again and again.
pub fn learn_colors(app: &App) {
    app_colors::learn(app, app.settings.borrow().audio.apps.clone());
}

/// Fills the window with the current settings.
pub fn show(app: &App) {
    let state = app.ui.global::<SettingsState>();
    let settings = app.settings.borrow();
    let displays = app.displays.borrow();
    let microphones = app.microphones.borrow();
    let texts = app.texts();
    let choices = Choices {
        settings: &settings,
        displays: &displays,
        microphones: microphones.as_deref(),
        texts: &texts,
    };
    let choice = |id| view(&choices.entries(id), &settings);
    state.set_monitor(choice(ChoiceId::Monitor));
    state.set_resolution(choice(ChoiceId::Resolution));
    state.set_fps(choice(ChoiceId::Fps));
    state.set_bitrate(choice(ChoiceId::Bitrate));
    state.set_codec(choice(ChoiceId::Codec));
    state.set_replay_seconds(settings.replay.seconds as i32);
    state.set_microphone(choice(ChoiceId::Microphone));
    state.set_microphone_device(choice(ChoiceId::MicrophoneDevice));
    state.set_microphone_missing(choices.is_microphone_missing());
    state.set_language(choice(ChoiceId::Language));

    state.set_clips_limit(choice(ChoiceId::ClipsLimit));
    state.set_small_files(settings.video.small_files);
    state.set_replay_enabled(settings.replay.enabled);
    state.set_show_cursor(settings.video.show_cursor);
    state.set_autostart(settings.start_with_windows);
    state.set_notices(settings.show_notices);
    show_tracks(&state, tracks(&settings.audio, &texts, &app.colors.get()));
    state.set_output_folder(settings.output_folder.display().to_string().into());

    let length = texts.duration(settings.replay.seconds);
    let description = if settings.replay.enabled {
        texts.with("replay.on", "length", &length)
    } else {
        texts.with("replay.off", "length", &length)
    };
    state.set_replay_description(description.into());
    state.set_replay_save(replay_text(settings.replay.seconds, SAVE_REPLAY, &texts).into());
    let short = replay_text(settings.replay.seconds, SHORT_LENGTH, &texts);
    state.set_replay_short(texts.with("replay.short", "length", &short).into());
    state.set_video_specs(choices.video_specs().join(" · ").into());
    state.set_size_per_minute(
        texts
            .with("video.size", "size", &choices.estimated_size(60))
            .into(),
    );

    let name = |hotkey: Option<Hotkey>| hotkey.map(hotkey_name).unwrap_or_default().into();
    state.set_record_hotkey(name(settings.hotkeys.record));
    state.set_replay_hotkey(name(settings.hotkeys.save_replay));
    let talk_keys = &settings.hotkeys.microphone;
    state.set_talk_keys(list(talk_keys.iter().copied().map(hotkey_name)));
    state.set_microphone_hotkey(short_names(talk_keys).into());
    state.set_mark_hotkey(name(settings.hotkeys.mark));
    state.set_microphone_uses_key(matches!(
        settings.audio.microphone,
        MicrophoneMode::PushToTalk | MicrophoneMode::Toggle
    ));
}

/// The first key and how many more there are, such as `Right Ctrl +2`.
fn short_names(hotkeys: &[Hotkey]) -> String {
    match hotkeys {
        [] => String::new(),
        [only] => hotkey_name(*only),
        [first, others @ ..] => format!("{} +{}", hotkey_name(*first), others.len()),
    }
}

/// The texts for seconds and for whole minutes. Words around a number change with
/// it in some languages, so each needs its own sentence.
const SAVE_REPLAY: [&str; 2] = ["replay.save_seconds", "replay.save_minutes"];
const SHORT_LENGTH: [&str; 2] = ["unit.seconds_short", "unit.minutes_short"];

fn replay_text(seconds: u32, [in_seconds, in_minutes]: [&str; 2], texts: &Texts) -> String {
    if seconds.is_multiple_of(60) {
        texts.with(in_minutes, "count", &(seconds / 60).to_string())
    } else {
        texts.with(in_seconds, "count", &seconds.to_string())
    }
}

fn tracks(audio: &AudioConfig, texts: &Texts, colors: &AppColors) -> Vec<TrackRow> {
    let row = |name: String, kind, on| TrackRow {
        brand: brand(&name, colors),
        short_name: match kind {
            SoundKind::Others => texts.get("audio.others_short").into(),
            _ => name.as_str().into(),
        },
        name: name.into(),
        kind,
        on,
    };
    let microphone_on = audio.microphone != MicrophoneMode::Off;
    audio
        .tracks()
        .into_iter()
        .map(|track| match track {
            TrackId::Game => row(texts.get("audio.game"), SoundKind::Game, true),
            TrackId::App(app) => row(app, SoundKind::App, true),
            TrackId::Others => row(texts.get("audio.others"), SoundKind::Others, audio.others),
            TrackId::Microphone => row(
                texts.get("audio.microphone"),
                SoundKind::Microphone,
                microphone_on,
            ),
        })
        .collect()
}

/// Keeps the rows if it can, so they do not lose the keyboard.
fn show_tracks(state: &SettingsState, tracks: Vec<TrackRow>) {
    let shown = state.get_tracks();
    if shown.row_count() != tracks.len() {
        state.set_tracks(ModelRc::from(Rc::new(VecModel::from(tracks))));
        return;
    }
    for (index, track) in tracks.into_iter().enumerate() {
        if shown.row_data(index).as_ref() != Some(&track) {
            shown.set_row_data(index, track);
        }
    }
}

fn view(entries: &[Entry], settings: &Settings) -> Choice {
    let index = entries
        .iter()
        .position(|entry| entry.settings == *settings)
        .map_or(-1, |index| index as i32);
    Choice {
        options: list(entries.iter().map(|entry| entry.label.clone())),
        index,
    }
}

fn list(texts: impl Iterator<Item = String>) -> ModelRc<SharedString> {
    ModelRc::from(Rc::new(VecModel::from_iter(texts.map(SharedString::from))))
}

/// Changes the settings, shows them at once and passes them on to the service.
fn change(app: &App, change: impl FnOnce(&mut Settings)) {
    let mut settings = app.settings.borrow().clone();
    change(&mut settings);
    let settings = settings.sanitized();
    app.settings.replace(settings.clone());
    app.update_language();
    show(app);
    app.service
        .send(Request::Apply(Box::new(settings)), |app, outcome| {
            if let Err(reason) = outcome {
                app.toasts.problem(app, "settings.failed", &reason);
                load(app);
            }
        });
}

fn choose(app: &App, id: ChoiceId, index: i32) {
    let entry = {
        let microphones = app.microphones.borrow();
        let choices = Choices {
            settings: &app.settings.borrow(),
            displays: &app.displays.borrow(),
            microphones: microphones.as_deref(),
            texts: &app.texts(),
        };
        choices.entries(id).into_iter().nth(index as usize)
    };
    if let Some(entry) = entry {
        change(app, |settings| *settings = entry.settings);
    }
}

fn toggle(settings: &mut Settings, id: ToggleId, on: bool) {
    match id {
        ToggleId::Replay => settings.replay.enabled = on,
        ToggleId::Others => settings.audio.others = on,
        ToggleId::Cursor => settings.video.show_cursor = on,
        ToggleId::Autostart => settings.start_with_windows = on,
        ToggleId::SmallFiles => settings.video.small_files = on,
        ToggleId::Notices => settings.show_notices = on,
    }
}

/// Offers the apps that make sound now and have no track yet.
fn find_apps(app: &App) {
    app.service.send(Request::Apps, |app, outcome| {
        let Ok(Response::Apps(mut apps)) = outcome else {
            return;
        };
        // One of these may be chosen next.
        app_colors::learn(app, apps.clone());
        let chosen = app.settings.borrow().audio.apps.clone();
        apps.retain(|name| {
            !chosen
                .iter()
                .any(|chosen| chosen.eq_ignore_ascii_case(name))
        });
        app.ui
            .global::<SettingsState>()
            .set_available_apps(list(apps.into_iter()));
    });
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
                Err(reason) => app.toasts.problem(app, "settings.failed", &reason),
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

fn pick_folder(app: &App) {
    let current = app.settings.borrow().output_folder.clone();
    std::thread::spawn(move || match shell::pick_folder(&current) {
        Ok(Some(folder)) => {
            in_window(|app| change(app, |settings| settings.output_folder = folder));
        }
        Ok(None) => {}
        Err(error) => {
            in_window(move |app| {
                app.toasts
                    .problem(app, "settings.failed", &error.to_string());
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_minutes_are_not_shown_in_seconds() {
        let texts = Texts::new(shadowcut_i18n::Language::Turkish);
        assert_eq!(replay_text(120, SHORT_LENGTH, &texts), "2 dk");
        assert_eq!(replay_text(90, SHORT_LENGTH, &texts), "90 sn");
        assert_eq!(
            replay_text(60, SAVE_REPLAY, &texts),
            "Son 1 dakikayı kaydet"
        );
    }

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
        assert!(short_names(&hotkeys.microphone).ends_with(" +1"));
        // The same key again changes nothing.
        set_hotkey(&mut hotkeys, HotkeyId::Microphone, mark);
        assert_eq!(hotkeys.microphone.len(), 2);
        set_hotkey(&mut hotkeys, HotkeyId::Record, mark);
        assert_eq!(hotkeys.microphone, [first]);
    }
}
