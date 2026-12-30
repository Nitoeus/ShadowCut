//! The sounds of a recording, in the order of its tracks.

use shadowcut_config::{AppColors, AudioConfig, MicrophoneMode, Settings, TrackId};
use shadowcut_i18n::Texts;
use shadowcut_protocol::{Request, Response};
use slint::ComponentHandle;

use super::hotkeys::short_names;
use super::{change, list, update_rows};
use crate::app::{App, with_app};
use crate::app_colors;
use crate::microphones::mode_key;
use crate::sound_look::brand;
use crate::ui::{SettingsState, SoundKind, TrackRow};

pub fn connect(app: &App) {
    let state = app.ui.global::<SettingsState>();
    state.on_add_app(|name| {
        change_sounds(|audio| audio.apps.push(name.into()));
    });
    state.on_remove_app(|name| {
        change_sounds(|audio| audio.apps.retain(|app| name != *app));
    });
    state.on_move_track(|from, to| {
        change_sounds(|audio| audio.move_track(from as usize, to as usize));
    });
    state.on_switch_track(|index, on| {
        change_sounds(|audio| {
            if let Some(track) = audio.tracks().get(index as usize) {
                audio.switch(track, on);
            }
        });
    });
    state.on_find_apps(|| with_app(find_apps));
}

fn change_sounds(change_audio: impl FnOnce(&mut AudioConfig)) {
    with_app(|app| change(app, |settings| change_audio(&mut settings.audio)));
}

pub fn show(app: &App) {
    let state = app.ui.global::<SettingsState>();
    let rows = rows(&app.settings.borrow(), &app.texts(), &app.colors.get());
    if let Some(tracks) = update_rows(&state.get_tracks(), rows) {
        state.set_tracks(tracks);
    }
}

fn rows(settings: &Settings, texts: &Texts, colors: &AppColors) -> Vec<TrackRow> {
    let audio = &settings.audio;
    let row = |track: TrackId| {
        let on = audio.is_on(&track);
        let (name, kind) = match track {
            TrackId::Game => (texts.get("audio.game"), SoundKind::Game),
            TrackId::App(app) => (app, SoundKind::App),
            TrackId::Others => (texts.get("audio.others"), SoundKind::Others),
            TrackId::Microphone => (texts.get("audio.microphone"), SoundKind::Microphone),
        };
        TrackRow {
            brand: brand(&name, colors),
            short_name: match kind {
                SoundKind::Others => texts.get("audio.others_short").into(),
                _ => name.as_str().into(),
            },
            remark: match kind {
                SoundKind::Microphone => microphone_remark(settings, texts).into(),
                _ => "".into(),
            },
            name: name.into(),
            kind,
            on,
        }
    };
    audio.tracks().into_iter().map(row).collect()
}

/// When the microphone is heard, such as `Push to talk, Right Ctrl`.
fn microphone_remark(settings: &Settings, texts: &Texts) -> String {
    let mode = settings.audio.microphone_mode();
    let text = texts.get(mode_key(mode));
    let keys = match mode {
        MicrophoneMode::Off => return String::new(),
        MicrophoneMode::AlwaysOn => String::new(),
        MicrophoneMode::PushToTalk | MicrophoneMode::Toggle => {
            short_names(&settings.hotkeys.microphone, texts)
        }
    };
    if keys.is_empty() {
        text
    } else {
        format!("{text}, {keys}")
    }
}

/// Offers the apps that make sound now and have no track yet.
pub fn find_apps(app: &App) {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_microphone_tells_how_it_opens() {
        let texts = Texts::new(shadowcut_i18n::Language::Turkish);
        let mut settings = Settings::default();
        let row = |settings: &Settings| {
            let rows = rows(settings, &texts, &AppColors::default());
            (rows[1].on, rows[1].remark.to_string())
        };
        assert_eq!(row(&settings), (true, "Bas konuş, Sağ Ctrl".to_owned()));
        settings.audio.set_microphone(MicrophoneMode::AlwaysOn);
        assert_eq!(row(&settings), (true, "Hep açık".to_owned()));
        settings.audio.switch(&TrackId::Microphone, false);
        assert_eq!(row(&settings), (false, String::new()));
    }
}
