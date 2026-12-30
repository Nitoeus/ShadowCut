use std::time::Duration;

use shadowcut_capture::Display;
use shadowcut_config::{Codec, Settings, TrackId};
use shadowcut_engine::{
    AppFilter, AudioTrack, MicrophoneGate, ReplaySettings, ReplayStorage, SessionSettings,
    TrackSource,
};
use shadowcut_i18n::{Language, Texts};
use shadowcut_media::{VideoCodec, VideoSettings};
use shadowcut_platform::local_data_folder;

/// Pixels in both directions. NVIDIA cards only encode larger pictures as HEVC.
const LARGEST_H264: u32 = 4096;

/// Picks the chosen monitor, or the primary one if it is not connected.
pub fn pick_display(settings: &Settings, displays: Vec<Display>) -> Option<Display> {
    let chosen = displays
        .iter()
        .position(|display| Some(&display.name) == settings.video.display.as_ref())
        .unwrap_or(0);
    displays.into_iter().nth(chosen)
}

/// Translates the user's settings into what the engine needs.
pub fn session_settings(
    settings: &Settings,
    display: &Display,
    gate: &MicrophoneGate,
) -> SessionSettings {
    let (width, height) = output_size((display.width, display.height), settings.video.height);
    SessionSettings {
        video: VideoSettings {
            codec: video_codec(settings.video.codec, (width, height)),
            width,
            height,
            fps: settings.video.fps,
            bitrate: u64::from(settings.video.bitrate_mbps) * 1_000_000,
        },
        tracks: audio_tracks(settings, gate),
        left_out: apps_left_out(settings),
        mix_name: texts(settings).get("editor.all_sounds"),
        show_cursor: settings.video.show_cursor,
        replay: settings.replay.enabled.then(|| ReplaySettings {
            length: Duration::from_secs(settings.replay.seconds.into()),
            storage: ReplayStorage::Disk(local_data_folder()),
        }),
    }
}

pub fn texts(settings: &Settings) -> Texts {
    Texts::new(Language::choose(settings.language.as_deref()))
}

fn audio_tracks(settings: &Settings, gate: &MicrophoneGate) -> Vec<AudioTrack> {
    let texts = texts(settings);
    recorded_tracks(settings)
        .into_iter()
        .map(|track| {
            let (name, source) = match track {
                TrackId::Game => (texts.get("audio.game"), TrackSource::Apps(AppFilter::Game)),
                TrackId::App(app) => (app.clone(), TrackSource::Apps(AppFilter::Named(vec![app]))),
                TrackId::Others => (
                    texts.get("audio.others"),
                    TrackSource::Apps(AppFilter::Others),
                ),
                TrackId::Microphone => (
                    texts.get("audio.microphone"),
                    TrackSource::Microphone {
                        id: microphone_id(settings).map(str::to_owned),
                        gate: gate.clone(),
                    },
                ),
            };
            AudioTrack { name, source }
        })
        .collect()
}

fn microphone_id(settings: &Settings) -> Option<&str> {
    let device = settings.audio.microphone_device.as_ref()?;
    Some(&device.id)
}

/// The tracks that are turned on, in the order of the file.
fn recorded_tracks(settings: &Settings) -> Vec<TrackId> {
    let audio = &settings.audio;
    let mut tracks = audio.tracks();
    tracks.retain(|track| audio.is_on(track));
    tracks
}

/// Apps whose tracks are turned off must not be heard with all others.
fn apps_left_out(settings: &Settings) -> Vec<AppFilter> {
    let audio = &settings.audio;
    let tracks = audio.tracks().into_iter();
    let off = tracks.filter(|track| !audio.is_on(track));
    off.filter_map(|track| match track {
        TrackId::Game => Some(AppFilter::Game),
        TrackId::App(app) => Some(AppFilter::Named(vec![app])),
        TrackId::Others | TrackId::Microphone => None,
    })
    .collect()
}

fn video_codec(wanted: Codec, (width, height): (u32, u32)) -> VideoCodec {
    match wanted {
        Codec::H264 if width.max(height) <= LARGEST_H264 => VideoCodec::H264,
        Codec::H264 | Codec::Hevc => VideoCodec::Hevc,
    }
}

/// Keeps the monitor's shape and never enlarges the picture. Encoders need even
/// dimensions.
fn output_size((width, height): (u32, u32), wanted: Option<u32>) -> (u32, u32) {
    let new_height = wanted.unwrap_or(height).min(height);
    let new_width = u64::from(width) * u64::from(new_height) / u64::from(height.max(1));
    (new_width as u32 / 2 * 2, new_height / 2 * 2)
}

/// Whether new settings need a new session to take effect.
pub fn needs_restart(old: &Settings, new: &Settings) -> bool {
    let has_microphone = new.audio.is_on(&TrackId::Microphone);
    let names = |settings: &Settings| Language::choose(settings.language.as_deref());
    old.video != new.video
        || old.replay != new.replay
        || recorded_tracks(old) != recorded_tracks(new)
        || apps_left_out(old) != apps_left_out(new)
        || (has_microphone && microphone_id(old) != microphone_id(new))
        || names(old) != names(new)
}

#[cfg(test)]
mod tests {
    use shadowcut_config::{MicrophoneDevice, MicrophoneMode};

    use super::*;

    #[test]
    fn scales_down_but_never_up() {
        assert_eq!(output_size((2560, 1440), None), (2560, 1440));
        assert_eq!(output_size((2560, 1440), Some(1080)), (1920, 1080));
        assert_eq!(output_size((2560, 1440), Some(2160)), (2560, 1440));
        assert_eq!(output_size((3440, 1440), Some(1080)), (2580, 1080));
    }

    #[test]
    fn uses_hevc_for_pictures_that_h264_cannot_hold() {
        let codec = |size| video_codec(Codec::H264, size);
        assert_eq!(codec((3840, 2160)), VideoCodec::H264);
        assert_eq!(codec((4096, 2160)), VideoCodec::H264);
        assert_eq!(codec((5120, 1440)), VideoCodec::Hevc);
        // A monitor that stands on its side.
        assert_eq!(codec((1440, 5120)), VideoCodec::Hevc);
        // A lower resolution fits again.
        let smaller = output_size((5120, 1440), Some(1080));
        assert_eq!(codec(smaller), VideoCodec::H264);
        assert_eq!(video_codec(Codec::Hevc, (1920, 1080)), VideoCodec::Hevc);
    }

    #[test]
    fn creates_a_track_for_every_entry() {
        let mut settings = Settings {
            language: Some("en".to_owned()),
            ..Settings::default()
        };
        settings.audio.apps = vec!["Discord".to_owned(), "Spotify".to_owned()];
        let gate = MicrophoneGate::new(false);
        let names = |settings: &Settings| -> Vec<String> {
            audio_tracks(settings, &gate)
                .into_iter()
                .map(|track| track.name)
                .collect()
        };
        assert_eq!(
            names(&settings),
            [
                "Game",
                "Microphone",
                "Discord",
                "Spotify",
                "System and other apps"
            ]
        );
        settings.audio.move_track(1, 4);
        assert_eq!(names(&settings)[..3], ["Game", "Discord", "Spotify"]);
        settings.audio.others = false;
        settings.audio.microphone = MicrophoneMode::Off;
        assert_eq!(names(&settings), ["Game", "Discord", "Spotify"]);
    }

    #[test]
    fn apps_that_are_turned_off_are_not_heard_with_the_others() {
        let mut settings = Settings::default();
        assert!(apps_left_out(&settings).is_empty());
        let old = settings.clone();
        for track in settings.audio.tracks() {
            settings.audio.switch(&track, false);
        }
        assert!(recorded_tracks(&settings).is_empty());
        let left_out = apps_left_out(&settings);
        let chat = AppFilter::Named(vec!["Discord".to_owned()]);
        assert_eq!(left_out, [AppFilter::Game, chat]);
        assert!(needs_restart(&old, &settings));
        // Its sound belongs to the others from now on.
        let old = settings.clone();
        settings.audio.apps.clear();
        assert!(needs_restart(&old, &settings));
    }

    #[test]
    fn restarts_only_for_changes_that_matter() {
        let old = Settings::default();
        let mut new = old.clone();
        new.hotkeys.record = None;
        new.audio.microphone = MicrophoneMode::AlwaysOn;
        assert!(!needs_restart(&old, &new));
        // Only the order of what is recorded matters.
        new.audio.others = false;
        let mut old = new.clone();
        new.audio.move_track(3, 0);
        assert!(!needs_restart(&old, &new));
        new.audio.move_track(3, 0);
        assert!(needs_restart(&old, &new));
        old = new.clone();
        new.video.fps = 144;
        assert!(needs_restart(&old, &new));
    }

    #[test]
    fn another_microphone_matters_only_while_it_is_recorded() {
        let mut old = Settings::default();
        let mut new = old.clone();
        new.audio.microphone_device = Some(MicrophoneDevice {
            id: "a".to_owned(),
            name: "Headset".to_owned(),
        });
        assert!(needs_restart(&old, &new));
        old.audio.microphone = MicrophoneMode::Off;
        new.audio.microphone = MicrophoneMode::Off;
        assert!(!needs_restart(&old, &new));
    }
}
