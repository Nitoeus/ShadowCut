//! Which microphone is recorded, and when.

use shadowcut_config::{MicrophoneDevice, MicrophoneMode};
use shadowcut_protocol::{Request, Response};

use crate::app::App;
use crate::choices::{Choices, Entry};
use crate::settings_page;

/// Asks which microphones are connected now, and shows them.
pub fn find(app: &App) {
    app.service.send(Request::Microphones, |app, outcome| {
        if let Ok(Response::Microphones(microphones)) = outcome {
            app.microphones.replace(Some(microphones));
            settings_page::show(app);
        }
    });
}

/// The text for when the microphone is heard.
pub fn mode_key(mode: MicrophoneMode) -> &'static str {
    match mode {
        MicrophoneMode::Off => "microphone.off",
        MicrophoneMode::AlwaysOn => "microphone.always_on",
        MicrophoneMode::PushToTalk => "microphone.push_to_talk",
        MicrophoneMode::Toggle => "microphone.toggle",
    }
}

impl Choices<'_> {
    pub fn microphone_modes(&self) -> Vec<Entry> {
        [
            MicrophoneMode::Off,
            MicrophoneMode::AlwaysOn,
            MicrophoneMode::PushToTalk,
            MicrophoneMode::Toggle,
        ]
        .map(|mode| {
            self.text(mode_key(mode), |settings| {
                settings.audio.set_microphone(mode);
            })
        })
        .into()
    }

    /// The chosen one stays in the list while it is not connected.
    pub fn microphone_devices(&self) -> Vec<Entry> {
        let chosen = self.settings.audio.microphone_device.as_ref();
        let default = self.text("microphone.default", |settings| {
            settings.audio.microphone_device = None;
        });
        let connected = self.microphones.unwrap_or_default().iter().map(|device| {
            // Windows may show another name by now, but it is still the same one.
            let saved = chosen.filter(|chosen| chosen.id == device.id);
            self.device(&device.name, saved.unwrap_or(device))
        });
        let missing = chosen
            .filter(|chosen| !self.is_connected(chosen))
            .map(|chosen| self.device(&chosen.name, chosen));
        std::iter::once(default)
            .chain(connected)
            .chain(missing)
            .collect()
    }

    /// Nothing is missing until the connected ones are known.
    pub fn is_microphone_missing(&self) -> bool {
        let chosen = self.settings.audio.microphone_device.as_ref();
        self.microphones.is_some() && chosen.is_some_and(|chosen| !self.is_connected(chosen))
    }

    fn is_connected(&self, device: &MicrophoneDevice) -> bool {
        self.microphones
            .is_some_and(|connected| connected.iter().any(|other| other.id == device.id))
    }

    fn device(&self, name: &str, device: &MicrophoneDevice) -> Entry {
        self.entry(name.to_owned(), |settings| {
            settings.audio.microphone_device = Some(device.clone());
        })
    }
}

#[cfg(test)]
mod tests {
    use shadowcut_config::Settings;
    use shadowcut_i18n::{Language, Texts};

    use super::*;

    fn device(id: &str, name: &str) -> MicrophoneDevice {
        MicrophoneDevice {
            id: id.to_owned(),
            name: name.to_owned(),
        }
    }

    /// The names in the list, the chosen one, and whether that one is missing.
    fn shown(
        chosen: Option<MicrophoneDevice>,
        connected: Option<&[MicrophoneDevice]>,
    ) -> (Vec<String>, Option<usize>, bool) {
        let mut settings = Settings::default();
        settings.audio.microphone_device = chosen;
        let choices = Choices {
            settings: &settings,
            displays: &[],
            microphones: connected,
            texts: &Texts::new(Language::English),
        };
        let entries = choices.microphone_devices();
        let index = entries.iter().position(|entry| entry.settings == settings);
        let names = entries.into_iter().map(|entry| entry.label).collect();
        (names, index, choices.is_microphone_missing())
    }

    #[test]
    fn follows_windows_unless_one_is_chosen() {
        let connected = [device("a", "Desk"), device("b", "Headset")];
        let (names, index, missing) = shown(None, Some(&connected));
        assert_eq!(names, ["Windows default", "Desk", "Headset"]);
        assert_eq!((index, missing), (Some(0), false));
    }

    #[test]
    fn keeps_a_choice_that_got_a_new_name() {
        let connected = [device("a", "Desk"), device("b", "Headset 2")];
        let (names, index, missing) = shown(Some(device("b", "Headset")), Some(&connected));
        assert_eq!(names, ["Windows default", "Desk", "Headset 2"]);
        assert_eq!((index, missing), (Some(2), false));
    }

    #[test]
    fn keeps_a_choice_that_is_not_connected() {
        let connected = [device("a", "Desk")];
        let chosen = || Some(device("b", "Headset"));
        let (names, index, missing) = shown(chosen(), Some(&connected));
        assert_eq!(names, ["Windows default", "Desk", "Headset"]);
        assert_eq!((index, missing), (Some(2), true));
        // Not known yet.
        let (_, index, missing) = shown(chosen(), None);
        assert_eq!((index, missing), (Some(1), false));
    }
}
