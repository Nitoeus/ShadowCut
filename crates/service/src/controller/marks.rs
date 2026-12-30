use anyhow::Context;
use shadowcut_engine::EngineError;
use shadowcut_platform::{add_mark, time_since_boot};
use shadowcut_protocol::NoticeKind;

use super::{Controller, lock};

impl Controller {
    /// Marks this moment in the running recording. Does nothing without one.
    pub fn mark_moment(&self) {
        // Another operation may take a while, and the moment must not move.
        let moment = time_since_boot();
        let state = lock(&self.state);
        if !self.is_recording() {
            return;
        }
        let marked = state
            .session
            .as_ref()
            .ok_or(EngineError::NotRecording)
            .and_then(|active| active.session.place_in_recording(moment))
            .map_err(anyhow::Error::from)
            .and_then(|(path, micros)| {
                add_mark(&path, micros).context("could not write the mark")?;
                Ok(micros)
            });
        match marked {
            Ok(micros) => {
                if let Some(recording) = &mut *lock(&self.recording) {
                    recording.marks += 1;
                }
                let time = Some(clock(micros));
                self.notices.add(NoticeKind::MomentMarked, time, None);
            }
            Err(error) => self.notices.add_problem(NoticeKind::MarkFailed, &error),
        }
    }
}

/// Such as `0:01:05`.
fn clock(micros: i64) -> String {
    let seconds = micros / 1_000_000;
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    format!("{hours}:{minutes:02}:{seconds:02}")
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use shadowcut_config::{MicrophoneMode, Settings, SettingsStore};
    use shadowcut_platform::marks_of;

    use super::*;

    #[test]
    fn marks_are_shown_like_a_clock() {
        assert_eq!(clock(65_900_000), "0:01:05");
        assert_eq!(clock(3_723_000_000), "1:02:03");
    }

    /// Records the real screen for a few seconds.
    #[test]
    #[ignore = "needs a monitor and NVENC"]
    fn marks_moments_of_a_recording() {
        let folder = std::env::temp_dir().join(format!("shadowcut-marked-{}", std::process::id()));
        let store = SettingsStore::at(folder.join("settings.json"));
        let mut settings = Settings {
            output_folder: folder.join("videos"),
            ..Settings::default()
        };
        settings.audio.microphone = MicrophoneMode::Off;
        store.save(&settings).unwrap();
        let controller = Controller::new(store).unwrap();
        // Without a recording, there is nothing to mark.
        controller.mark_moment();
        assert_eq!(controller.status().notice, None);

        controller.start_recording().unwrap();
        for _ in 0..2 {
            std::thread::sleep(Duration::from_millis(1500));
            controller.mark_moment();
            let notice = controller.status().notice.unwrap();
            assert_eq!(notice.kind, NoticeKind::MomentMarked, "{:?}", notice.detail);
        }
        let status = controller.status();
        assert_eq!(status.marks, 2);
        assert!(status.recording_bytes > 0);
        controller.stop_recording().unwrap();
        let video = controller.status().notice.unwrap().file.unwrap();
        let marks = marks_of(&video);
        println!("{marks:?}");
        assert_eq!(marks.len(), 2);
        assert!((1_000_000..1_800_000).contains(&marks[0]));
        assert!((1_450_000..1_700_000).contains(&(marks[1] - marks[0])));
        std::fs::remove_dir_all(folder).unwrap();
    }
}
