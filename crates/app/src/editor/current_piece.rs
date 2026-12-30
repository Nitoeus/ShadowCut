//! The picture at the playhead. While nothing is selected, the panel next to the
//! preview shows its settings.

use shadowcut_editor::{Item, Span};
use slint::ComponentHandle;

use super::session::Session;
use super::timeline::sound_name;
use super::view::exact_clock;
use super::zooms::visible_zooms;
use crate::app::App;
use crate::ui::EditorState;

#[derive(Default)]
pub struct CurrentPiece {
    /// What the timeline showed last.
    pub shown: Option<u32>,
    /// A slider changes this one, even if the playhead goes on to the next.
    pinned: Option<u32>,
    /// The small picture that is shown in the ready-made colors: its time in the
    /// footage, and its height.
    pub preview: Option<(i64, u32)>,
}

impl Session {
    /// `None` while something else is chosen.
    pub(super) fn current_picture(&self) -> Option<u32> {
        if !self.selection.is_empty() || self.selected_zoom.is_some() {
            return None;
        }
        let seen = self.seen_picture().map(|(piece, _)| piece.id);
        self.current.pinned.or(seen)
    }

    /// Stays with this picture until the mouse lets go.
    pub(super) fn pin_current(&mut self) {
        self.current.pinned = self.current_picture();
    }

    pub(super) fn unpin_current(&mut self) {
        self.current.pinned = None;
    }

    /// Tells what the settings belong to, and how long that is.
    pub(super) fn show_heading(&self, app: &App) {
        let texts = app.texts();
        let picture = |id| {
            let index = self.edit().picture_index(id).unwrap_or(0);
            let number = (index + 1).to_string();
            let title = texts.with("setting.piece", "number", &number);
            (title, self.edit().span_of(Item::Picture(id)))
        };
        let (title, span) = if let Some(chosen) = self.selected_zoom {
            let zooms = visible_zooms(self.edit()).into_iter();
            let mut shown = zooms.filter(|(zoom, _)| *zoom == chosen).map(|(_, at)| at);
            (texts.get("setting.zoom_title"), shown.next_back())
        } else {
            match self.selection[..] {
                [] => self.current_picture().map(picture).unwrap_or_default(),
                [Item::Picture(id)] => picture(id),
                [item @ Item::Sound(track, _)] => (
                    sound_name(self.info(), track, &texts),
                    self.edit().span_of(item),
                ),
                _ => {
                    let count = self.selection.len().to_string();
                    (texts.with("editor.selected_many", "count", &count), None)
                }
            }
        };
        let length = span.map(|span: Span| exact_clock(span.length(), 1));
        let state = app.ui.global::<EditorState>();
        state.set_settings_title(title.into());
        state.set_settings_length(length.unwrap_or_default().into());
    }
}
