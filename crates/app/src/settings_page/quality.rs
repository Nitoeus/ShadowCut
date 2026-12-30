//! What recordings look like, and for how long the drive has room.

use slint::ComponentHandle;

use super::{change, update_rows, with_choices};
use crate::app::{App, with_app};
use crate::choices::Choices;
use crate::ui::SettingsState;

const HOUR: u32 = 3600;

pub fn connect(app: &App) {
    let state = app.ui.global::<SettingsState>();
    state.on_choose_preset(|index| {
        with_app(|app| {
            let chosen = with_choices(app, |choices| choices.with_preset(index as usize));
            if let Some(chosen) = chosen {
                change(app, |settings| *settings = chosen);
            }
        });
    });
}

pub fn show(state: &SettingsState, choices: &Choices) {
    let texts = choices.texts;
    if let Some(presets) = update_rows(&state.get_presets(), choices.presets()) {
        state.set_presets(presets);
    }
    let place = |place: Option<usize>| place.map_or(-1, |place| place as i32);
    state.set_preset(place(choices.used_preset()));
    let mut hint = texts.get("video.bitrate_hint");
    let recommended = choices.recommended_bitrate();
    if let Some((_, bitrate)) = &recommended {
        let fits = texts.with("video.bitrate_fits", "value", bitrate);
        hint = format!("{hint} {fits}");
    }
    state.set_bitrate_hint(hint.into());
    state.set_recommended_bitrate(place(recommended.and_then(|(place, _)| place)));
    state.set_video_specs(choices.video_specs().into());
    let minute = texts.size(choices.estimated_size(60));
    state.set_size_per_minute(texts.with("video.size", "size", &minute).into());
}

pub fn show_room(app: &App) {
    let free = app.clips.free_space.get();
    let text = with_choices(app, |choices| room(choices, free));
    app.ui.global::<SettingsState>().set_room(text.into());
}

/// What an hour needs, and how many fit on the drive if that is known.
fn room(choices: &Choices, free: Option<u64>) -> String {
    let texts = choices.texts;
    let hour = choices.estimated_size(HOUR);
    let needed = texts.with("video.room", "size", &texts.size(hour));
    let Some(free) = free else {
        return needed;
    };
    let hours = (free / hour.max(1)).to_string();
    let free = texts.size(free);
    let left = if hours == "0" {
        texts.with("video.room_low", "free", &free)
    } else {
        texts.with_all("video.room_left", &[("free", &free), ("hours", &hours)])
    };
    format!("{needed} {left}")
}

#[cfg(test)]
mod tests {
    use shadowcut_config::Settings;

    use super::*;
    use crate::choices::tests::with_choices;

    #[test]
    fn tells_how_many_hours_fit() {
        let text = |free: Option<u64>| {
            with_choices(&Settings::default(), (1080, 60), |choices| {
                room(choices, free)
            })
        };
        let needed = text(None);
        assert!(needed.contains("16.8 GB"), "{needed}");
        let plenty = text(Some(412 << 30));
        assert!(plenty.starts_with(&needed), "{plenty}");
        assert!(
            plenty.contains("412 GB") && plenty.contains("24"),
            "{plenty}"
        );
        let little = text(Some(5 << 30));
        assert!(
            little.contains("5.0 GB") && !little.contains(" 0 "),
            "{little}"
        );
    }
}
