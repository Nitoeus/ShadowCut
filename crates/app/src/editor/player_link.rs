use std::sync::{Arc, Mutex, PoisonError};

use shadowcut_editor::{ClipEdit, Footage, Player, PlayerEvent, Position};
use slint::{Rgb8Pixel, SharedPixelBuffer};

use crate::app::App;

type Pixels = SharedPixelBuffer<Rgb8Pixel>;

/// What a player tells, on the thread of the window.
pub type Report = Box<dyn FnOnce(&App, &mut dyn PlayerView) + Send>;

/// Shows what a player reports.
pub trait PlayerView {
    fn show_picture(&mut self, app: &App, picture: Pixels);
    fn show_playback(&mut self, app: &App, position: Position);
    fn playback_ended(&mut self, app: &App);
    /// Nothing can be shown anymore.
    fn player_failed(&mut self, app: &App, reason: &str);
}

/// What the player reported since the window looked the last time.
#[derive(Default)]
struct Latest {
    picture: Option<Pixels>,
    position: Option<Position>,
    /// The window was already asked to look.
    is_announced: bool,
}

/// Starts a player. `deliver` brings its reports to the window.
///
/// If the window is busy, it only receives the newest picture and position
/// instead of a growing queue.
pub fn start(
    footage: Footage,
    edit: ClipEdit,
    size: (u32, u32),
    deliver: impl Fn(Report) + Send + 'static,
) -> Player {
    let latest = Arc::new(Mutex::new(Latest::default()));
    Player::open(footage, edit, size, move |event| match event {
        PlayerEvent::Picture(picture) => {
            let pixels = Pixels::clone_from_slice(
                picture.pixels.as_flattened(),
                picture.width,
                picture.height,
            );
            announce(&deliver, &latest, |latest| latest.picture = Some(pixels));
        }
        PlayerEvent::Position(position) => {
            announce(&deliver, &latest, |latest| latest.position = Some(position));
        }
        PlayerEvent::Ended => deliver(Box::new(|app, view| view.playback_ended(app))),
        PlayerEvent::Failed(error) => {
            let reason = error.to_string();
            deliver(Box::new(move |app, view| view.player_failed(app, &reason)));
        }
    })
}

fn announce(
    deliver: &impl Fn(Report),
    latest: &Arc<Mutex<Latest>>,
    change: impl FnOnce(&mut Latest),
) {
    let mut news = latest.lock().unwrap_or_else(PoisonError::into_inner);
    change(&mut news);
    if std::mem::replace(&mut news.is_announced, true) {
        return;
    }
    drop(news);
    let latest = Arc::clone(latest);
    deliver(Box::new(move |app, view| {
        let news = std::mem::take(&mut *latest.lock().unwrap_or_else(PoisonError::into_inner));
        if let Some(picture) = news.picture {
            view.show_picture(app, picture);
        }
        if let Some(position) = news.position {
            view.show_playback(app, position);
        }
    }));
}
