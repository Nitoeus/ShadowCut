//! Audio capture per application and from the microphone, and playback.

mod activation;
mod apps;
mod error;
mod format;
mod microphones;
mod mixer;
mod output;
mod priority;
mod sound_queue;
mod stream;
mod sum;

pub use apps::{AudioApp, list_audio_apps};
pub use error::{AudioError, Result};
pub use format::{CHANNELS, SAMPLE_RATE, wave_format};
pub use microphones::{Microphone, default_microphone, is_microphone_connected, list_microphones};
pub use mixer::{SourceClock, TrackMixer, frame_at};
pub use output::AudioOutput;
pub use stream::{AudioChunk, AudioSource, AudioStream};
pub use sum::Mixer;
