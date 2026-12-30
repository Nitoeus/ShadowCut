//! Wires capture, audio and encoding into a recording session.

mod audio_pipeline;
mod error;
mod gap;
mod intake;
mod microphone_gate;
mod outputs;
mod permanent;
mod recording_file;
mod replay;
mod ring;
mod router;
mod routing;
mod session;
mod video_encoding;
mod video_pipeline;

pub use audio_pipeline::AudioTrack;
pub use error::{EngineError, Result};
pub use microphone_gate::MicrophoneGate;
pub use replay::ReplaySettings;
pub use ring::ReplayStorage;
pub use router::TrackSource;
pub use routing::AppFilter;
pub(crate) use session::VIDEO_TRACK;
pub use session::{Session, SessionSettings};
pub use video_pipeline::FrameCounts;
