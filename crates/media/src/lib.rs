//! Hardware video encoding and decoding, sound encoding and decoding, and the
//! MP4 files around them.

mod area;
mod audio_decoder;
mod audio_encoder;
mod color_converter;
mod drawing;
mod error;
mod ffmpeg;
mod gpu_frames;
mod look;
mod mp4_index;
mod muxer;
mod packet;
mod picture_order;
mod picture_reader;
mod picture_scaler;
mod picture_source;
mod png;
mod reader;
mod resampler;
mod rotation;
mod settings;
mod sound_file;
#[cfg(test)]
mod testing;
mod track_clock;
mod track_format;
mod video_decoder;
mod video_encoder;
mod wav;

pub use area::Area;
pub use audio_decoder::AudioDecoder;
pub use audio_encoder::AudioEncoder;
pub use color_converter::ColorConverter;
pub use error::{MediaError, Result};
pub use gpu_frames::{GpuFrame, GpuFramePool};
pub use look::{Colors, Look};
pub use muxer::Mp4Writer;
pub use packet::EncodedPacket;
pub use picture_reader::{Picture, PictureReader};
pub use picture_scaler::PictureScaler;
pub use png::write_png;
pub use reader::{FrameInfo, MediaReader, frame_rate};
pub use settings::{AudioFormat, RateControl, VideoCodec, VideoSettings};
pub use sound_file::{SoundFile, SoundFormat};
pub use track_clock::TrackClock;
pub use track_format::TrackFormat;
pub use video_decoder::{DecodedFrame, VideoDecoder};
pub use video_encoder::VideoEncoder;
