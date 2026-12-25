//! Clips that the mouse carries: to a folder on the page, or out of the window
//! to another program.

use std::cell::Cell;
use std::time::Duration;

use slint::platform::{PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, Timer, TimerMode};
use windows::Win32::Foundation::{HWND, POINT};

use crate::app::{App, with_app};
use crate::clip_menu;
use crate::clip_texts::counted;
use crate::clips_page;
use crate::shell::{self, DragEnd, mouse};
use crate::single_instance;
use crate::ui::ClipDrag;

const POLL_INTERVAL: Duration = Duration::from_millis(15);

#[derive(Default)]
pub struct Dragging {
    /// Follows the mouse after it came back from outside. The window library
    /// does not know then that a button is down.
    poll: Timer,
    /// The list changed on the disk. Showing that would end the drag.
    refresh_waits: Cell<bool>,
}

pub fn connect(app: &App) {
    let state = app.ui.global::<ClipDrag>();
    state.on_started(|id| with_app(|app| start(app, id)));
    state.on_moved(|| with_app(leave_if_outside));
    state.on_ended(|| with_app(ended));
}

/// Whether the list must stay as it is. It is then shown again afterwards.
pub fn holds_list(app: &App) -> bool {
    let is_dragging = app.ui.global::<ClipDrag>().get_active();
    if is_dragging {
        app.clips.dragging.refresh_waits.set(true);
    }
    is_dragging
}

fn start(app: &App, id: i32) {
    clip_menu::choose(app, id);
    let files = app.clips.chosen.borrow();
    let state = app.ui.global::<ClipDrag>();
    state.set_count(files.len() as i32);
    state.set_text(
        counted(
            "clips.moving_one",
            "clips.moving",
            files.len(),
            &app.texts(),
        )
        .into(),
    );
    if let Some(grabbed) = clips_page::file_at(app, id) {
        state.set_title(clips_page::title_of(app, &grabbed).into());
        state.set_preview(app.clips.pictures().preview(&grabbed.path));
    }
}

fn ended(app: &App) {
    app.clips.dragging.poll.stop();
    if app.clips.dragging.refresh_waits.take() {
        clips_page::refresh(app);
    }
}

fn leave_if_outside(app: &App) {
    let Some(window) = single_instance::window() else {
        return;
    };
    let state = app.ui.global::<ClipDrag>();
    let scale = app.ui.window().scale_factor();
    let place = POINT {
        x: (state.get_x() * scale) as i32,
        y: (state.get_y() * scale) as i32,
    };
    if !mouse::is_over(window, mouse::on_screen(window, place)) {
        leave(app, window);
    }
}

/// Lets Windows carry the clips on, because other programs only know its way.
fn leave(app: &App, window: HWND) {
    app.clips.dragging.poll.stop();
    app.ui.global::<ClipDrag>().set_active(false);
    shell::after_events(window, move || with_app(|app| hand_over(app, window)));
}

fn hand_over(app: &App, window: HWND) {
    // Windows keeps the end of the drag for itself, so the card that was pressed
    // would wait for it forever.
    let release = WindowEvent::PointerReleased {
        position: LogicalPosition::new(-1.0, -1.0),
        button: PointerEventButton::Left,
    };
    for event in [release, WindowEvent::PointerExited] {
        // Fails only without a window.
        let _ = app.ui.window().dispatch_event_with_result(event);
    }
    let chosen = app.clips.chosen.borrow().clone();
    let files: Vec<_> = chosen.into_iter().map(|file| file.path).collect();
    match shell::drag_out(window, &files) {
        Ok(DragEnd::Returned) => come_back(app, window),
        Ok(DragEnd::Finished) => ended(app),
        Err(error) => {
            clips_page::report(&error);
            ended(app);
        }
    }
}

fn come_back(app: &App, window: HWND) {
    follow(app, window);
    app.ui.global::<ClipDrag>().set_active(true);
    let timer = &app.clips.dragging.poll;
    timer.start(TimerMode::Repeated, POLL_INTERVAL, move || {
        with_app(|app| {
            let state = app.ui.global::<ClipDrag>();
            if mouse::is_escape_down() {
                state.invoke_cancel();
                return;
            }
            let is_over = follow(app, window);
            if !mouse::is_button_down() {
                state.invoke_release();
            } else if !is_over {
                leave(app, window);
            }
        });
    });
}

/// Moves the card to the mouse. `false` if the mouse is over something else.
fn follow(app: &App, window: HWND) -> bool {
    let Some(place) = mouse::position() else {
        return true;
    };
    let on_page = mouse::in_window(window, place);
    let scale = app.ui.window().scale_factor();
    let state = app.ui.global::<ClipDrag>();
    state.set_x(on_page.x as f32 / scale);
    state.set_y(on_page.y as f32 / scale);
    mouse::is_over(window, place)
}
