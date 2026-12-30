//! Which monitor is recorded.

use shadowcut_protocol::{DisplayInfo, Request, Response};

use crate::app::App;
use crate::choices::{Choices, Entry};
use crate::settings_page;

/// Asks which monitors are connected now, and shows them.
pub fn find(app: &App) {
    app.service.send(Request::Displays, |app, outcome| {
        if let Ok(Response::Displays(displays)) = outcome {
            app.displays.replace(displays);
            settings_page::show(app);
        }
    });
}

/// The number that Windows gave a monitor. Unlike its place in the list, it
/// stays the same when another one is unplugged.
fn number(name: &str) -> &str {
    name.strip_prefix(r"\\.\DISPLAY").unwrap_or(name)
}

impl Choices<'_> {
    /// The chosen one stays in the list while it is not connected.
    pub fn monitors(&self) -> Vec<Entry> {
        let primary = self.text("video.primary", |settings| settings.video.display = None);
        let connected = self
            .displays
            .iter()
            .map(|display| self.monitor(&display.name, self.monitor_label(display)));
        let missing = self.missing_monitor().map(|name| {
            let label = if self.displays.is_empty() {
                format!("{} {}", self.texts.get("video.monitor"), number(name))
            } else {
                self.texts
                    .with("video.not_connected", "monitor", number(name))
            };
            self.monitor(name, label)
        });
        std::iter::once(primary)
            .chain(connected)
            .chain(missing)
            .collect()
    }

    /// Nothing is missing until the connected ones are known.
    pub fn is_monitor_missing(&self) -> bool {
        !self.displays.is_empty() && self.missing_monitor().is_some()
    }

    fn missing_monitor(&self) -> Option<&str> {
        let chosen = self.settings.video.display.as_deref()?;
        let is_connected = self.displays.iter().any(|display| display.name == chosen);
        (!is_connected).then_some(chosen)
    }

    /// Such as `2: 2560 × 1440, 144 Hz`. Of several that look the same, only the
    /// primary one can be told apart by more than its number.
    fn monitor_label(&self, display: &DisplayInfo) -> String {
        let look = |display: &DisplayInfo| {
            let (width, height) = (display.width, display.height);
            format!("{width} × {height}, {} Hz", display.refresh_hz)
        };
        let own_look = look(display);
        let has_twin = self
            .displays
            .iter()
            .any(|other| other.name != display.name && look(other) == own_look);
        let mut name = number(&display.name).to_owned();
        if display.is_primary && has_twin {
            name = self.texts.with("video.primary_number", "monitor", &name);
        }
        format!("{name}: {own_look}")
    }

    fn monitor(&self, name: &str, label: String) -> Entry {
        self.entry(label, |settings| {
            settings.video.display = Some(name.to_owned());
        })
    }
}

#[cfg(test)]
mod tests {
    use shadowcut_config::Settings;
    use shadowcut_i18n::{Language, Texts};

    use super::*;

    fn display(number: u32, height: u32) -> DisplayInfo {
        DisplayInfo {
            name: format!(r"\\.\DISPLAY{number}"),
            width: height * 16 / 9,
            height,
            refresh_hz: 60,
            is_primary: number == 1,
        }
    }

    /// The names in the list, the chosen one, and whether that one is missing.
    fn shown(chosen: Option<u32>, connected: &[DisplayInfo]) -> (Vec<String>, Option<usize>, bool) {
        let mut settings = Settings::default();
        settings.video.display = chosen.map(|number| display(number, 0).name);
        let choices = Choices {
            settings: &settings,
            displays: connected,
            microphones: None,
            texts: &Texts::new(Language::English),
        };
        let entries = choices.monitors();
        let index = entries.iter().position(|entry| entry.settings == settings);
        let names = entries.into_iter().map(|entry| entry.label).collect();
        (names, index, choices.is_monitor_missing())
    }

    #[test]
    fn monitors_keep_their_numbers() {
        let connected = [display(1, 1440), display(3, 1080)];
        let (names, index, missing) = shown(Some(3), &connected);
        assert_eq!(
            names,
            [
                "Primary monitor",
                "1: 2560 × 1440, 60 Hz",
                "3: 1920 × 1080, 60 Hz"
            ]
        );
        assert_eq!((index, missing), (Some(2), false));
        assert_eq!(shown(None, &connected).1, Some(0));
    }

    #[test]
    fn keeps_a_monitor_that_is_not_connected() {
        let (names, index, missing) = shown(Some(2), &[display(1, 1440)]);
        assert_eq!(names[2], "2: not connected");
        assert_eq!((names.len(), index, missing), (3, Some(2), true));
        // Not known yet.
        let (names, index, missing) = shown(Some(2), &[]);
        assert_eq!(names, ["Primary monitor", "Monitor 2"]);
        assert_eq!((index, missing), (Some(1), false));
    }

    #[test]
    fn marks_the_primary_one_of_equal_monitors() {
        let connected = [display(1, 1080), display(2, 1080), display(3, 1440)];
        let (names, ..) = shown(None, &connected);
        assert_eq!(names[1], "1 (primary): 1920 × 1080, 60 Hz");
        assert_eq!(names[2], "2: 1920 × 1080, 60 Hz");
        assert_eq!(names[3], "3: 2560 × 1440, 60 Hz");
    }
}
