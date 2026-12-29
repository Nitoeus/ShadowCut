//! Cuts clips: what remains of them, how that looks and sounds, and the new file.

mod changes;
mod clip;
mod crop;
mod edit;
mod error;
mod export;
mod footage;
mod history;
mod mixing;
mod music;
mod old_edit;
mod piece;
mod player;
mod playlist;
mod sound_program;
mod sound_source;
mod spans;
mod still;
mod stretch;
mod style;
mod thumbnails;
mod video_source;
mod waveform;
mod zoom;

pub use changes::Excerpt;
pub use clip::ClipInfo;
pub use crop::Crop;
pub use edit::{ClipEdit, LOUDEST, TrackEdit};
pub use error::{EditorError, Result};
pub use export::{
    Estimate, Estimator, ExportOptions, Limits, Quality, SoundFileOptions, SoundLayout, can_copy,
    can_fit, export, export_sounds,
};
pub use footage::{Footage, SavedClip};
pub use history::{Gesture, History};
pub use old_edit::SavedEdit;
pub use piece::{Item, PicturePiece, SoundPiece};
pub use player::{Player, PlayerEvent, Position};
pub use playlist::{Part, Playlist};
pub use shadowcut_media::{Colors, RateControl, SoundFormat, VideoCodec};
pub use spans::Span;
pub use still::save_still;
pub use style::{Fade, Style};
pub use thumbnails::read_thumbnails;
pub use waveform::{Peaks, read_peaks};
pub use zoom::{HIGHEST_ZOOM, LOWEST_ZOOM, SHORTEST as SHORTEST_ZOOM, Zoom, Zooms};
