use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::Result;
use shadowcut_audio::{list_audio_apps, list_microphones};
use shadowcut_capture::Display;
use shadowcut_config::{MicrophoneDevice, Settings};
use shadowcut_input::{HotkeyListener, KeyChange, record_hotkey};
use shadowcut_platform::running_programs;
use shadowcut_protocol::{DisplayInfo, Request, Response};

use crate::controller::Controller;
use crate::tray::TrayHandle;

/// Apps that people talk or listen with. They are offered as soon as they run,
/// because some open their sound output only for a call.
const SOUND_APPS: [&str; 14] = [
    "Discord",
    "DiscordPTB",
    "DiscordCanary",
    "Spotify",
    "TeamSpeak",
    "ts3client_win64",
    "Mumble",
    "Skype",
    "Slack",
    "Zoom",
    "ms-teams",
    "Telegram",
    "WhatsApp",
    "vlc",
];
const SUPERVISE_INTERVAL: Duration = Duration::from_secs(1);
const HOTKEY_PATIENCE: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Record,
    SaveReplay,
    Microphone,
    Mark,
}

/// Answers the window and reacts to hotkeys.
#[derive(Clone)]
pub struct Service(Arc<Inner>);

struct Inner {
    controller: Arc<Controller>,
    hotkeys: HotkeyListener<Action>,
    tray: TrayHandle,
    is_running: AtomicBool,
}

impl Service {
    pub fn start(controller: Arc<Controller>, tray: TrayHandle) -> Self {
        let target = Arc::clone(&controller);
        let hotkeys = HotkeyListener::start(move |action, change| {
            let controller = Arc::clone(&target);
            match (action, change) {
                (Action::Microphone, _) => controller.microphone_key(change),
                // Saving takes a moment, and push-to-talk must keep working.
                (Action::Record, KeyChange::Pressed) => {
                    std::thread::spawn(move || {
                        controller.toggle_recording();
                        tray.refresh();
                    });
                }
                (Action::SaveReplay, KeyChange::Pressed) => {
                    std::thread::spawn(move || {
                        // Problems were already turned into a notice for the user.
                        let _ = controller.save_replay();
                        tray.refresh();
                    });
                }
                (Action::Mark, KeyChange::Pressed) => {
                    std::thread::spawn(move || {
                        controller.mark_moment();
                        tray.refresh();
                    });
                }
                _ => {}
            }
        });
        Self(Arc::new(Inner {
            controller,
            hotkeys,
            tray,
            is_running: AtomicBool::new(true),
        }))
    }

    /// Starts the hotkeys and, if it is turned on, instant replay.
    pub fn begin(&self) {
        self.watch_hotkeys(&self.0.controller.settings());
        let service = self.clone();
        std::thread::spawn(move || {
            while service.0.is_running.load(Ordering::Relaxed) {
                service.0.controller.supervise();
                service.0.tray.refresh();
                std::thread::sleep(SUPERVISE_INTERVAL);
            }
        });
    }

    pub fn shut_down(&self) {
        self.0.is_running.store(false, Ordering::Relaxed);
        self.0.controller.suspend();
    }

    pub fn answer(&self, request: Request) -> Response {
        self.try_answer(request)
            .unwrap_or_else(|error| Response::Failed(format!("{error:#}")))
    }

    fn try_answer(&self, request: Request) -> Result<Response> {
        let controller = &self.0.controller;
        Ok(match request {
            Request::Status => Response::Status(controller.status()),
            Request::Settings => Response::Settings(Box::new(controller.settings())),
            Request::Apply(settings) => {
                controller.apply(*settings)?;
                self.watch_hotkeys(&controller.settings());
                Response::Done
            }
            Request::StartRecording => controller.start_recording().map(|()| Response::Done)?,
            Request::StopRecording => controller.stop_recording().map(|()| Response::Done)?,
            Request::SaveReplay => controller.save_replay().map(|()| Response::Done)?,
            Request::Mark => {
                controller.mark_moment();
                Response::Done
            }
            Request::Displays => Response::Displays(displays()?),
            Request::Microphones => Response::Microphones(microphones()?),
            Request::Apps => Response::Apps(app_names()?),
            Request::RecordHotkey => {
                // The current hotkeys must not act while a new one is chosen.
                self.0.hotkeys.watch([]);
                let hotkey = record_hotkey(HOTKEY_PATIENCE);
                self.watch_hotkeys(&controller.settings());
                Response::Hotkey(hotkey)
            }
            Request::Quit => {
                self.0.tray.quit();
                Response::Done
            }
        })
    }

    fn watch_hotkeys(&self, settings: &Settings) {
        let hotkeys = &settings.hotkeys;
        let talking = hotkeys.microphone.iter();
        self.0.hotkeys.watch(
            [
                (Action::Record, hotkeys.record),
                (Action::SaveReplay, hotkeys.save_replay),
                (Action::Mark, hotkeys.mark),
            ]
            .into_iter()
            .filter_map(|(action, hotkey)| Some((action, hotkey?, false)))
            .chain(talking.map(|hotkey| (Action::Microphone, *hotkey, true))),
        );
    }
}

fn displays() -> Result<Vec<DisplayInfo>> {
    let displays = Display::all()?;
    Ok(displays
        .into_iter()
        .map(|display| DisplayInfo {
            is_primary: display.is_primary(),
            name: display.name,
            width: display.width,
            height: display.height,
            refresh_hz: display.refresh_hz,
        })
        .collect())
}

fn microphones() -> Result<Vec<MicrophoneDevice>> {
    Ok(list_microphones()?
        .into_iter()
        .map(|microphone| MicrophoneDevice {
            id: microphone.id,
            name: microphone.name,
        })
        .collect())
}

fn app_names() -> Result<Vec<String>> {
    let mut names: Vec<_> = list_audio_apps()?.into_iter().map(|app| app.name).collect();
    let running = running_programs();
    let silent = SOUND_APPS.into_iter();
    let silent = silent.filter(|name| running.contains(&name.to_lowercase()));
    names.extend(silent.map(str::to_owned));
    names.sort_by_key(|name| name.to_lowercase());
    names.dedup_by_key(|name| name.to_lowercase());
    Ok(names)
}
