//! Shows the current picture in each of the ready-made colors.

use shadowcut_editor::Colors;
use slint::{ComponentHandle, Image, ModelRc, Rgb8Pixel, SharedPixelBuffer, VecModel};

use super::picture_settings::PRESETS;
use super::session::Session;
use crate::app::App;
use crate::ui::EditorState;

impl Session {
    /// Follows the playhead. While playing, that would only cost power.
    pub(super) fn show_color_previews(&mut self, app: &App) {
        if self.is_playing {
            return;
        }
        let Some((place, picture)) = self.timeline.picture_near(self.previewed_time()) else {
            return;
        };
        if self.current.preview == Some(place) {
            return;
        }
        let Some(pixels) = picture.to_rgb8() else {
            return;
        };
        self.current.preview = Some(place);
        let previews = PRESETS.map(|colors| Image::from_rgb8(in_colors(&pixels, colors)));
        app.ui
            .global::<EditorState>()
            .set_color_previews(ModelRc::from(std::rc::Rc::new(VecModel::from_iter(
                previews,
            ))));
    }

    /// The time of the footage at the playhead, or in the middle of a chosen
    /// picture that is somewhere else.
    fn previewed_time(&self) -> i64 {
        let chosen = self.chosen_pictures();
        let seen = self.seen_picture();
        let elsewhere = seen
            .is_none_or(|(piece, _)| !chosen.contains(&piece.id))
            .then(|| self.edit().picture(*chosen.first()?))
            .flatten()
            .map(|piece| i64::midpoint(piece.source.start, piece.source.end));
        elsewhere.or(seen.map(|(_, time)| time)).unwrap_or_default()
    }
}

fn in_colors(
    picture: &SharedPixelBuffer<Rgb8Pixel>,
    colors: Colors,
) -> SharedPixelBuffer<Rgb8Pixel> {
    let mut changed = picture.clone();
    if colors != Colors::default() {
        colors.apply(changed.make_mut_bytes().as_chunks_mut().0);
    }
    changed
}
