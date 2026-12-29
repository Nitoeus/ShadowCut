//! Shows a clip of the list larger while the mouse rests on it.

use slint::ComponentHandle;

use crate::app::{App, with_app};
use crate::clips_page;
use crate::live_preview;
use crate::ui::{FilesState, LivePreview};

pub fn connect(app: &App) {
    let state = app.ui.global::<FilesState>();
    state.on_peek(|id| with_app(|app| show(app, id)));
}

fn show(app: &App, id: i32) {
    let Some(file) = clips_page::file_at(app, id) else {
        return;
    };
    let state = app.ui.global::<FilesState>();
    state.set_peek_title(clips_page::title_of(app, &file).into());
    state.set_peek_details(clips_page::details_of(app, &file).into());
    state.set_peek_picture(app.clips.pictures().preview(&file.path));
    state.set_peeked(id);
    app.ui.global::<LivePreview>().invoke_start(id);
}

/// The rows are about to change, and with them the clip below the mouse.
pub fn hide(app: &App) {
    let state = app.ui.global::<FilesState>();
    if state.get_peeked() >= 0 {
        state.set_peeked(-1);
        live_preview::stop(app);
    }
}
