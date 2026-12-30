use serde::{Deserialize, Serialize};

use crate::settings::{AudioConfig, MicrophoneMode};

/// One audio track of a recording.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrackId {
    Game,
    /// A program with a track of its own.
    App(String),
    /// Everything else together.
    Others,
    Microphone,
}

impl AudioConfig {
    /// All tracks in the order of the user, also those that are turned off.
    pub fn tracks(&self) -> Vec<TrackId> {
        let mut usual = vec![TrackId::Game, TrackId::Microphone];
        usual.extend(self.apps.iter().cloned().map(TrackId::App));
        usual.push(TrackId::Others);

        let mut tracks: Vec<TrackId> = Vec::new();
        for track in &self.order {
            if usual.contains(track) && !tracks.contains(track) {
                tracks.push(track.clone());
            }
        }
        // New tracks follow the one that usually comes before them.
        for (index, track) in usual.iter().enumerate() {
            if tracks.contains(track) {
                continue;
            }
            let before = index.checked_sub(1).map(|index| &usual[index]);
            let place = tracks
                .iter()
                .position(|known| Some(known) == before)
                .map_or(0, |place| place + 1);
            tracks.insert(place, track.clone());
        }
        tracks
    }

    /// Moves a track to another place in [`tracks`](Self::tracks).
    pub fn move_track(&mut self, from: usize, to: usize) {
        let mut tracks = self.tracks();
        if from < tracks.len() && to < tracks.len() {
            let track = tracks.remove(from);
            tracks.insert(to, track);
            self.order = tracks;
        }
    }

    /// Whether recordings get this track.
    pub fn is_on(&self, track: &TrackId) -> bool {
        match track {
            TrackId::Others => self.others,
            TrackId::Microphone => self.microphone_mode() != MicrophoneMode::Off,
            TrackId::Game | TrackId::App(_) => !self.switched_off.contains(track),
        }
    }

    /// Records a track, or leaves it out. Its place and how the microphone opens
    /// stay for the next time.
    pub fn switch(&mut self, track: &TrackId, on: bool) {
        if self.is_on(track) == on {
            return;
        }
        if *track == TrackId::Others {
            self.others = on;
        } else if on {
            self.switched_off.retain(|off| off != track);
            if *track == TrackId::Microphone && self.microphone == MicrophoneMode::Off {
                self.microphone = MicrophoneMode::PushToTalk;
            }
        } else {
            self.switched_off.push(track.clone());
        }
    }

    /// When the microphone is really heard.
    pub fn microphone_mode(&self) -> MicrophoneMode {
        if self.switched_off.contains(&TrackId::Microphone) {
            MicrophoneMode::Off
        } else {
            self.microphone
        }
    }

    /// Chooses when the microphone is heard, which also switches its track.
    pub fn set_microphone(&mut self, mode: MicrophoneMode) {
        if mode == MicrophoneMode::Off {
            self.switch(&TrackId::Microphone, false);
        } else if mode != self.microphone_mode() {
            self.microphone = mode;
            self.switch(&TrackId::Microphone, true);
        }
    }

    /// An app that is removed and added again is not switched off any more.
    pub(crate) fn forget_old_switches(&mut self) {
        let tracks = self.tracks();
        let mut known = Vec::new();
        self.switched_off.retain(|track| {
            let is_new = tracks.contains(track) && !known.contains(track);
            known.push(track.clone());
            is_new
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(name: &str) -> TrackId {
        TrackId::App(name.to_owned())
    }

    #[test]
    fn starts_with_the_usual_order() {
        let audio = AudioConfig::default();
        assert_eq!(
            audio.tracks(),
            [
                TrackId::Game,
                TrackId::Microphone,
                app("Discord"),
                TrackId::Others
            ]
        );
    }

    #[test]
    fn keeps_the_chosen_order_when_apps_change() {
        let mut audio = AudioConfig::default();
        audio.move_track(1, 0);
        audio.apps.push("Spotify".to_owned());
        assert_eq!(
            audio.tracks(),
            [
                TrackId::Microphone,
                TrackId::Game,
                app("Discord"),
                app("Spotify"),
                TrackId::Others
            ]
        );
        audio.apps.clear();
        assert_eq!(
            audio.tracks(),
            [TrackId::Microphone, TrackId::Game, TrackId::Others]
        );
        audio.move_track(0, 9);
        assert_eq!(audio.tracks()[0], TrackId::Microphone);
    }

    #[test]
    fn every_track_can_be_switched_off_and_on() {
        let start = AudioConfig::default();
        let mut audio = start.clone();
        for track in start.tracks() {
            assert!(audio.is_on(&track));
            audio.switch(&track, false);
            audio.switch(&track, false);
            assert!(!audio.is_on(&track), "{track:?}");
        }
        assert_eq!(audio.tracks(), start.tracks());
        assert_eq!(audio.microphone_mode(), MicrophoneMode::Off);
        for track in start.tracks() {
            audio.switch(&track, true);
            assert!(audio.is_on(&track), "{track:?}");
        }
        assert_eq!(audio, start);
    }

    #[test]
    fn the_microphone_remembers_how_it_opens() {
        let mut audio = AudioConfig::default();
        audio.set_microphone(MicrophoneMode::Toggle);
        audio.set_microphone(MicrophoneMode::Off);
        assert!(!audio.is_on(&TrackId::Microphone));
        audio.switch(&TrackId::Microphone, true);
        assert_eq!(audio.microphone_mode(), MicrophoneMode::Toggle);
        // Older versions only knew that it is off.
        audio.microphone = MicrophoneMode::Off;
        let old = audio.clone();
        audio.set_microphone(MicrophoneMode::Off);
        assert_eq!(audio, old);
        audio.switch(&TrackId::Microphone, true);
        assert_eq!(audio.microphone_mode(), MicrophoneMode::PushToTalk);
        audio.switch(&TrackId::Microphone, false);
        audio.set_microphone(MicrophoneMode::AlwaysOn);
        assert_eq!(audio.microphone_mode(), MicrophoneMode::AlwaysOn);
    }

    #[test]
    fn an_app_that_comes_back_is_on() {
        let mut audio = AudioConfig::default();
        audio.switch(&app("Discord"), false);
        audio.apps.clear();
        audio.forget_old_switches();
        audio.apps.push("Discord".to_owned());
        assert!(audio.is_on(&app("Discord")));
    }

    #[test]
    fn is_readable_in_the_settings_file() {
        let order = [TrackId::Game, app("Discord")];
        let text = serde_json::to_string(&order).unwrap();
        assert_eq!(text, r#"["game",{"app":"Discord"}]"#);
    }
}
