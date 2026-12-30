mod hotkeys;
mod quality;
mod tracks;

use std::rc::Rc;

use shadowcut_config::{ReplayConfig, Settings};
use shadowcut_i18n::Texts;
use shadowcut_protocol::{Request, Response};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::app::{App, in_window, with_app};
use crate::app_colors;
use crate::choices::{Choices, Entry, SHORT_LENGTH, length_text};
use crate::microphones;
use crate::monitors;
use crate::shell;
use crate::ui::{Choice, ChoiceId, SettingsState, ToggleId};

pub use quality::show_room;

const SAVE_REPLAY: [&str; 2] = ["replay.save_seconds", "replay.save_minutes"];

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
    state.on_find_monitors(|| with_app(monitors::find));
    state.on_find_microphones(|| with_app(microphones::find));
    state.on_change_folder(|| with_app(pick_folder));
    hotkeys::connect(app);
    quality::connect(app);
    tracks::connect(app);
}

/// Gets the settings that the service really uses.
pub fn load(app: &App) {
    monitors::find(app);
    app.service.send(Request::Settings, |app, outcome| {
        if let Ok(Response::Settings(settings)) = outcome {
            app.settings.replace(*settings);
            app.update_language();
            show(app);
            learn_colors(app);
        }
    });
    microphones::find(app);
    tracks::find_apps(app);
}

/// Apps can only be learned while they run, so this is tried again and again.
pub fn learn_colors(app: &App) {
    app_colors::learn(app, app.settings.borrow().audio.apps.clone());
}

/// Fills the window with the current settings.
pub fn show(app: &App) {
    let state = app.ui.global::<SettingsState>();
    let settings = app.settings.borrow();
    let texts = app.texts();
    with_choices(app, |choices| {
        let choice = |shown: Choice, id| view(shown, &choices.entries(id), &settings);
        state.set_monitor(choice(state.get_monitor(), ChoiceId::Monitor));
        state.set_monitor_missing(choices.is_monitor_missing());
        state.set_resolution(choice(state.get_resolution(), ChoiceId::Resolution));
        state.set_fps(choice(state.get_fps(), ChoiceId::Fps));
        state.set_bitrate(choice(state.get_bitrate(), ChoiceId::Bitrate));
        state.set_codec(choice(state.get_codec(), ChoiceId::Codec));
        state.set_replay_length(choice(state.get_replay_length(), ChoiceId::ReplayLength));
        state.set_microphone(choice(state.get_microphone(), ChoiceId::Microphone));
        let microphones = state.get_microphone_device();
        state.set_microphone_device(choice(microphones, ChoiceId::MicrophoneDevice));
        state.set_microphone_missing(choices.is_microphone_missing());
        state.set_language(choice(state.get_language(), ChoiceId::Language));
        state.set_clips_limit(choice(state.get_clips_limit(), ChoiceId::ClipsLimit));
        quality::show(&state, choices);
    });
    show_room(app);
    show_replay(&state, &settings.replay, &texts);
    tracks::show(app);
    hotkeys::show(&state, &settings, &texts);

    state.set_show_cursor(settings.video.show_cursor);
    state.set_autostart(settings.start_with_windows);
    state.set_notices(settings.show_notices);
    state.set_output_folder(settings.output_folder.display().to_string().into());
}

fn show_replay(state: &SettingsState, replay: &ReplayConfig, texts: &Texts) {
    state.set_replay_enabled(replay.enabled);
    state.set_replay_seconds(replay.seconds as i32);
    let description = if replay.enabled {
        "replay.on"
    } else {
        "replay.off"
    };
    let length = texts.duration(replay.seconds);
    state.set_replay_description(texts.with(description, "length", &length).into());
    state.set_replay_save(length_text(replay.seconds, SAVE_REPLAY, texts).into());
    let short = length_text(replay.seconds, SHORT_LENGTH, texts);
    state.set_replay_short(texts.with("replay.short", "length", &short).into());
}

/// Reads the lists that fit the current settings.
fn with_choices<T>(app: &App, read: impl FnOnce(&Choices) -> T) -> T {
    let microphones = app.microphones.borrow();
    read(&Choices {
        settings: &app.settings.borrow(),
        displays: &app.displays.borrow(),
        microphones: microphones.as_deref(),
        texts: &app.texts(),
    })
}

/// Options that did not change stay the same model, so nothing is built anew.
fn view(shown: Choice, entries: &[Entry], settings: &Settings) -> Choice {
    let index = entries
        .iter()
        .position(|entry| entry.settings == *settings)
        .map_or(-1, |index| index as i32);
    let labels = entries.iter().map(|entry| entry.label.as_str());
    let options = if shown.options.iter().eq(labels.clone()) {
        shown.options
    } else {
        list(labels.map(str::to_owned))
    };
    Choice { options, index }
}

fn list(texts: impl Iterator<Item = String>) -> ModelRc<SharedString> {
    ModelRc::from(Rc::new(VecModel::from_iter(texts.map(SharedString::from))))
}

/// Keeps the rows if it can, so they do not lose the keyboard. Returns new ones
/// if there are more or fewer now.
fn update_rows<T: Clone + PartialEq + 'static>(
    shown: &ModelRc<T>,
    rows: Vec<T>,
) -> Option<ModelRc<T>> {
    if shown.row_count() != rows.len() {
        return Some(ModelRc::from(Rc::new(VecModel::from(rows))));
    }
    for (index, row) in rows.into_iter().enumerate() {
        if shown.row_data(index).as_ref() != Some(&row) {
            shown.set_row_data(index, row);
        }
    }
    None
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
            if let Err(failure) = outcome {
                let reason = failure.text(&app.texts());
                app.toasts.problem(app, "settings.failed", &reason);
                load(app);
            }
        });
}

fn choose(app: &App, id: ChoiceId, index: i32) {
    let entries = with_choices(app, |choices| choices.entries(id));
    if let Some(entry) = entries.into_iter().nth(index as usize) {
        change(app, |settings| *settings = entry.settings);
    }
}

fn toggle(settings: &mut Settings, id: ToggleId, on: bool) {
    match id {
        ToggleId::Replay => settings.replay.enabled = on,
        ToggleId::Cursor => settings.video.show_cursor = on,
        ToggleId::Autostart => settings.start_with_windows = on,
        ToggleId::Notices => settings.show_notices = on,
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
    fn saving_is_offered_in_whole_minutes() {
        let texts = Texts::new(shadowcut_i18n::Language::Turkish);
        let text = |seconds| length_text(seconds, SAVE_REPLAY, &texts);
        assert_eq!(text(60), "Son 1 dakikayı kaydet");
        assert_eq!(text(90), "Son 90 saniyeyi kaydet");
    }

    #[test]
    fn rows_that_stay_keep_their_model() {
        let shown = ModelRc::from(Rc::new(VecModel::from(vec![1, 2, 3])));
        assert!(update_rows(&shown, vec![1, 5, 3]).is_none());
        assert_eq!(shown.iter().collect::<Vec<_>>(), [1, 5, 3]);
        let fewer = update_rows(&shown, vec![1, 5]).unwrap();
        assert_eq!(fewer.row_count(), 2);
    }
}
