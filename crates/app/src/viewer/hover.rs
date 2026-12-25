//! The small picture above the time that the mouse points at.

use shadowcut_editor::Footage;
use slint::{ComponentHandle, Image};

use super::film::Film;
use super::in_film;
use crate::app::{App, clock};
use crate::editor::loading::{self, Requests};
use crate::ui::ViewerState;

/// Twice as many pixels as the window shows, for sharp screens.
const HEIGHT: u32 = 160;
const MOST_PICTURES: i64 = 120;
/// Closer pictures would hardly differ, because they are keyframes.
const LEAST_DISTANCE: i64 = 1_000_000;

/// Read once the mouse asks for the first one.
pub struct HoverPictures {
    /// The length of the clip that each picture stands for.
    distance: i64,
    pictures: Vec<Option<Image>>,
    /// The picture below the mouse.
    pointed: Option<usize>,
    is_loading: bool,
    requests: Requests,
}

impl HoverPictures {
    pub fn new(length: i64) -> Self {
        let distance = (length / MOST_PICTURES).max(LEAST_DISTANCE);
        let count = (length / distance).max(1) as usize;
        Self {
            distance,
            pictures: vec![None; count],
            pointed: None,
            is_loading: false,
            requests: Requests::default(),
        }
    }

    fn index_at(&self, time: i64) -> usize {
        ((time / self.distance) as usize).min(self.pictures.len() - 1)
    }

    fn load(&mut self, id: u64, footage: Footage) {
        if std::mem::replace(&mut self.is_loading, true) {
            return;
        }
        let times = (0..self.pictures.len() as i64)
            .map(|index| index * self.distance + self.distance / 2)
            .collect();
        let show = move |time, pixels| {
            in_film(id, move |app, film| {
                film.hover.take(app, time, Image::from_rgb8(pixels));
            });
        };
        loading::thumbnails(footage, times, HEIGHT, &self.requests, show);
    }

    fn take(&mut self, app: &App, time: i64, picture: Image) {
        let index = self.index_at(time);
        self.pictures[index] = Some(picture);
        if self.pointed == Some(index) {
            self.show(app);
        }
    }

    fn show(&self, app: &App) {
        let picture = self.pointed.and_then(|index| self.pictures[index].clone());
        app.ui
            .global::<ViewerState>()
            .set_hover_picture(picture.unwrap_or_default());
    }
}

/// Follows the mouse, which is at a place from 0 to 1.
pub fn point_at(app: &App, film: &mut Film, at: f32) {
    let time = film.time_at(at);
    let text = clock(time.unsigned_abs() / 1_000_000);
    app.ui.global::<ViewerState>().set_hover_time(text.into());
    film.hover.load(film.id, film.footage.clone());
    let index = Some(film.hover.index_at(time));
    if film.hover.pointed != index {
        film.hover.pointed = index;
        film.hover.show(app);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_time_has_a_picture() {
        for length in [0, 300_000, 30_000_000, 3_600_000_000] {
            let hover = HoverPictures::new(length);
            assert!(hover.pictures.len() <= MOST_PICTURES as usize);
            assert_eq!(hover.index_at(0), 0);
            assert_eq!(hover.index_at(length), hover.pictures.len() - 1);
        }
    }
}
