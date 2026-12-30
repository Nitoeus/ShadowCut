//! What the record page tells about the running recording.

use std::path::Path;

use shadowcut_i18n::Texts;
use shadowcut_protocol::{Request, Status};
use slint::ComponentHandle;

use crate::app::{App, clock, with_app};
use crate::clip_files::game_in_name;
use crate::clip_texts::{counted, game_title};
use crate::ui::AppState;

pub fn connect(app: &App) {
    let state = app.ui.global::<AppState>();
    // The service reports success and failure as a notice.
    state.on_mark_moment(|| with_app(|app| app.service.send(Request::Mark, |_, _| {})));
}

pub fn show(app: &App, status: &Status) {
    let state = app.ui.global::<AppState>();
    let texts = app.texts();
    state.set_recording(status.recording_seconds.is_some());
    state.set_recording_time(clock(status.recording_seconds.unwrap_or(0)).into());
    let file = status.recording_file.as_deref();
    let details = file.map(|file| details(file, status.recording_bytes, &texts));
    state.set_recording_details(details.unwrap_or_default().into());
    let marks = match status.marks {
        0 => texts.get("record.mark_hint"),
        marks => counted("record.marks_one", "record.marks", marks, &texts),
    };
    state.set_marks_text(marks.into());
}

/// The game and the size so far, such as `Portal · 3.6 GB`.
fn details(file: &Path, size: u64, texts: &Texts) -> String {
    let size = texts.size(size);
    match game_in_name(file) {
        Some(game) => format!("{} · {size}", game_title(&game, texts)),
        None => size,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn describes_a_running_recording() {
        let texts = Texts::new(shadowcut_i18n::Language::Turkish);
        let text = |name: &str| details(Path::new(name), 1536 << 20, &texts);
        let game = "D:/Clips/Portal/Portal 2026-12-22 21.15.04 Recording.mp4";
        assert_eq!(text(game), "Portal · 1,5 GB");
        let desktop = "D:/Clips/Desktop/Desktop 2026-12-22 21.15.04 Recording.mp4";
        assert_eq!(text(desktop), "Masaüstü · 1,5 GB");
        assert_eq!(text("D:/something.mp4"), "1,5 GB");
    }
}
