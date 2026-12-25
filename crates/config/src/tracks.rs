use serde::{Deserialize, Serialize};

use crate::settings::AudioConfig;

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
        let mut usual = vec![TrackId::Game];
        usual.extend(self.apps.iter().cloned().map(TrackId::App));
        usual.extend([TrackId::Others, TrackId::Microphone]);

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
                app("Discord"),
                TrackId::Others,
                TrackId::Microphone
            ]
        );
    }

    #[test]
    fn keeps_the_chosen_order_when_apps_change() {
        let mut audio = AudioConfig::default();
        audio.move_track(3, 0);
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
    fn is_readable_in_the_settings_file() {
        let order = [TrackId::Game, app("Discord")];
        let text = serde_json::to_string(&order).unwrap();
        assert_eq!(text, r#"["game",{"app":"Discord"}]"#);
    }
}
