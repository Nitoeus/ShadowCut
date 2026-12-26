//! The top line of the window. It belongs to the page, but moves the window like
//! the title bar of Windows does.

use std::ops::Range;

use slint::ComponentHandle;

use crate::app::{App, in_window, with_app};
use crate::editor;
use crate::shell;
use crate::single_instance;
use crate::ui::{MenuKind, OpenMenu, TitleBar, WindowAction};
use crate::window_frame::{self, Command};
use crate::window_place::{self, Place};

/// What a place in the window means to Windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// Belongs to the page.
    Page,
    /// Moves the window.
    Caption,
    /// Offers the layouts of Windows below the mouse.
    Maximize,
}

/// Where the top line has something to click. In logical pixels.
struct Layout {
    height: f32,
    controls: [Range<f32>; 3],
    maximize: Range<f32>,
}

impl Layout {
    fn part_at(&self, x: f32, y: f32) -> Part {
        if !(0.0..self.height).contains(&y) {
            Part::Page
        } else if self.maximize.contains(&x) {
            Part::Maximize
        } else if self.controls.iter().any(|control| control.contains(&x)) {
            Part::Page
        } else {
            Part::Caption
        }
    }
}

pub fn connect(app: &App) {
    app.ui.global::<TitleBar>().on_act(|action| {
        if let Some(window) = single_instance::window() {
            window_frame::run(
                window,
                match action {
                    WindowAction::Minimize => Command::Minimize,
                    WindowAction::Maximize => Command::ToggleMaximized,
                    WindowAction::Close => Command::Close,
                },
            );
        }
    });
}

/// Joins the title bar of Windows and the one of the page. If Windows refuses,
/// both stay below each other.
pub fn join(app: &App, place: Place) {
    if let Some(window) = single_instance::window() {
        window_frame::remove_border(window);
        let is_joined = window_frame::take_over_title_bar(window);
        app.ui.global::<TitleBar>().set_joined(is_joined);
        window_place::apply(window, place);
        shell::accept_files(window, |files| {
            in_window(move |app| editor::files_dropped(app, files));
        });
    }
}

/// `width` is the one of the whole window.
pub fn part_at(x: f32, y: f32, width: f32) -> Part {
    let mut part = Part::Page;
    with_app(|app| {
        let state = app.ui.global::<TitleBar>();
        let button = state.get_button_width();
        part = Layout {
            height: state.get_height(),
            controls: [
                state.get_left_start()..state.get_left_end(),
                state.get_middle_start()..state.get_middle_end(),
                state.get_right_start()..f32::INFINITY,
            ],
            maximize: width - 2.0 * button..width - button,
        }
        .part_at(x, y);
    });
    part
}

/// A click there does not reach the page, where it would close an open menu.
pub fn pressed() {
    with_app(|app| app.ui.global::<OpenMenu>().set_kind(MenuKind::None));
}

pub fn maximize_hovered(is_hovered: bool) {
    with_app(|app| {
        app.ui.global::<TitleBar>().set_maximize_hovered(is_hovered);
    });
}

/// Windows may report this while the window library is busy.
pub fn maximized(is_maximized: bool) {
    in_window(move |app| app.ui.global::<TitleBar>().set_maximized(is_maximized));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_empty_places_move_the_window() {
        let layout = Layout {
            height: 54.0,
            controls: [0.0..0.0, 300.0..600.0, 700.0..f32::INFINITY],
            maximize: 912.0..956.0,
        };
        assert_eq!(layout.part_at(20.0, 10.0), Part::Caption);
        assert_eq!(layout.part_at(450.0, 10.0), Part::Page);
        assert_eq!(layout.part_at(650.0, 53.0), Part::Caption);
        assert_eq!(layout.part_at(650.0, 54.0), Part::Page);
        assert_eq!(layout.part_at(890.0, 10.0), Part::Page);
        assert_eq!(layout.part_at(930.0, 10.0), Part::Maximize);
        assert_eq!(layout.part_at(980.0, 10.0), Part::Page);
    }
}
