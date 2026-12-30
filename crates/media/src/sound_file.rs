use std::ffi::{CStr, CString, c_int};
use std::path::Path;
use std::ptr::{self, NonNull};

use ffmpeg_sys_next as ff;

use crate::audio_encoder::AudioEncoder;
use crate::error::{MediaError, Result, check};
use crate::ffmpeg::{Packet, rational};
use crate::packet::EncodedPacket;
use crate::settings::{AudioCodec, AudioFormat};
use crate::track_format::TrackFormat;
use crate::wav::WavWriter;

const MP3_BITRATE: u64 = 320_000;
const M4A_BITRATE: u64 = 256_000;

/// The kinds of files that only have sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoundFormat {
    Mp3,
    M4a,
    /// Without any loss, and large.
    Wav,
}

impl SoundFormat {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Mp3 => "mp3",
            Self::M4a => "m4a",
            Self::Wav => "wav",
        }
    }
}

/// Writes a file with nothing but one sound.
pub struct SoundFile(Kind);

enum Kind {
    Encoded(Box<Encoded>),
    Wav(WavWriter),
}

struct Encoded {
    encoder: AudioEncoder,
    output: Output,
}

impl SoundFile {
    pub fn create(
        path: &Path,
        format: SoundFormat,
        sample_rate: u32,
        channels: u16,
    ) -> Result<Self> {
        let (codec, container, bitrate) = match format {
            SoundFormat::Mp3 => (AudioCodec::Mp3, c"mp3", MP3_BITRATE),
            SoundFormat::M4a => (AudioCodec::Aac, c"ipod", M4A_BITRATE),
            SoundFormat::Wav => {
                let writer = WavWriter::create(path, sample_rate, channels)?;
                return Ok(Self(Kind::Wav(writer)));
            }
        };
        let format = AudioFormat {
            sample_rate,
            channels,
            bitrate,
        };
        let encoder = AudioEncoder::with_codec(&format, codec)?;
        let output = Output::create(path, container, &encoder.unnamed_format()?)?;
        Ok(Self(Kind::Encoded(Box::new(Encoded { encoder, output }))))
    }

    /// Adds interleaved samples.
    pub fn write(&mut self, samples: &[f32]) -> Result<()> {
        match &mut self.0 {
            Kind::Wav(writer) => Ok(writer.write(samples)?),
            Kind::Encoded(encoded) => {
                encoded.pass_on(|encoder, write| encoder.encode(samples, write))
            }
        }
    }

    pub fn finish(self) -> Result<()> {
        match self.0 {
            Kind::Wav(writer) => Ok(writer.finish()?),
            Kind::Encoded(mut encoded) => {
                encoded.pass_on(|encoder, write| encoder.finish(write))?;
                encoded.output.finish()
            }
        }
    }
}

impl Encoded {
    /// Writes what the encoder produces and reports the first problem.
    fn pass_on(
        &mut self,
        encode: impl FnOnce(&mut AudioEncoder, &mut dyn FnMut(&EncodedPacket<'_>)) -> Result<()>,
    ) -> Result<()> {
        let mut written = Ok(());
        let output = &mut self.output;
        encode(&mut self.encoder, &mut |packet| {
            if written.is_ok() {
                written = output.write(packet);
            }
        })?;
        written
    }
}

/// A file of FFmpeg with a single track.
pub(crate) struct Output {
    context: NonNull<ff::AVFormatContext>,
    rate: u32,
    packet: Packet,
}

// SAFETY: the context is only used through `&mut`, so by one thread at a time.
unsafe impl Send for Output {}

impl Output {
    pub fn create(path: &Path, container: &CStr, track: &TrackFormat) -> Result<Self> {
        let invalid = || MediaError::InvalidPath(path.to_owned());
        let url = CString::new(path.to_str().ok_or_else(invalid)?).map_err(|_| invalid())?;
        let mut context = ptr::null_mut();
        // SAFETY: FFmpeg fills in the context, and `url` outlives the call.
        let code = unsafe {
            ff::av_log_set_level(ff::AV_LOG_ERROR);
            ff::avformat_alloc_output_context2(
                &mut context,
                ptr::null_mut(),
                container.as_ptr(),
                url.as_ptr(),
            )
        };
        check(code, "prepare the sound file")?;
        let output = Self {
            context: NonNull::new(context)
                .ok_or(MediaError::OutOfMemory("prepare the sound file"))?,
            rate: track.ticks_per_second(),
            packet: Packet::new()?,
        };
        let raw = output.context.as_ptr();
        // SAFETY: the context is valid and owns the new stream. `drop` frees
        // everything after an error.
        unsafe {
            let stream = ff::avformat_new_stream(raw, ptr::null());
            if stream.is_null() {
                return Err(MediaError::OutOfMemory("add a track"));
            }
            let code = ff::avcodec_parameters_copy((*stream).codecpar, track.as_ptr());
            check(code, "add a track")?;
            (*stream).time_base = rational(1, output.rate);
            let code = ff::avio_open(&mut (*raw).pb, url.as_ptr(), ff::AVIO_FLAG_WRITE as c_int);
            check(code, "create the sound file")?;
            let code = ff::avformat_write_header(raw, ptr::null_mut());
            check(code, "write the sound file")?;
        }
        Ok(output)
    }

    pub fn write(&mut self, encoded: &EncodedPacket<'_>) -> Result<()> {
        let size = c_int::try_from(encoded.data.len())
            .map_err(|_| MediaError::OutOfMemory("write the sound file"))?;
        let packet = self.packet.as_ptr();
        // SAFETY: the new packet holds exactly `size` bytes, and FFmpeg empties it
        // for reuse.
        unsafe {
            check(ff::av_new_packet(packet, size), "write the sound file")?;
            ptr::copy_nonoverlapping(encoded.data.as_ptr(), (*packet).data, encoded.data.len());
            (*packet).pts = encoded.pts;
            (*packet).dts = encoded.dts;
            (*packet).duration = encoded.duration;
            (*packet).flags |= ff::AV_PKT_FLAG_KEY as c_int;
            let stream = *(*self.context.as_ptr()).streams;
            ff::av_packet_rescale_ts(packet, rational(1, self.rate), (*stream).time_base);
            (*packet).stream_index = 0;
            let code = ff::av_interleaved_write_frame(self.context.as_ptr(), packet);
            check(code, "write the sound file")?;
        }
        Ok(())
    }

    pub fn finish(self) -> Result<()> {
        // SAFETY: the header was written, and nothing is written afterwards.
        let (written, closed) = unsafe {
            (
                ff::av_write_trailer(self.context.as_ptr()),
                ff::avio_closep(&mut (*self.context.as_ptr()).pb),
            )
        };
        check(written, "complete the sound file")?;
        check(closed, "complete the sound file").map(drop)
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        // The file is only still open after an error, and is then removed.
        unsafe {
            ff::avio_closep(&mut (*self.context.as_ptr()).pb);
            ff::avformat_free_context(self.context.as_ptr());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio_decoder::AudioDecoder;
    use crate::reader::MediaReader;

    const RATE: u32 = 48_000;

    /// A soft tone that is louder on the left.
    fn tone(rate: u32, frames: usize) -> Vec<f32> {
        (0..frames)
            .flat_map(|frame| {
                let angle = frame as f32 * 440.0 * std::f32::consts::TAU / rate as f32;
                [angle.sin() * 0.4, angle.sin() * 0.2]
            })
            .collect()
    }

    fn read(path: &Path) -> (i64, Vec<f32>) {
        let mut reader = MediaReader::open(path).unwrap();
        assert_eq!(reader.video_track(), None);
        let track = reader.audio_tracks()[0];
        let mut decoder = AudioDecoder::new(&reader.format(track).unwrap()).unwrap();
        let mut samples: Vec<f32> = Vec::new();
        while reader.read().unwrap().is_some() {
            decoder
                .decode(&reader, |start, new| {
                    // Nothing is missing and nothing comes twice.
                    assert_eq!(start, samples.len() as i64 / 2);
                    samples.extend(new);
                })
                .unwrap();
        }
        (reader.length(), samples)
    }

    fn loudness(samples: &[f32], channel: usize) -> f32 {
        // Without the edges, where encoders are not exact.
        let middle = &samples[samples.len() / 8 * 2..samples.len() / 8 * 6];
        let channel = middle.iter().skip(channel).step_by(2);
        channel.fold(0.0, |peak, sample| peak.max(sample.abs()))
    }

    #[test]
    fn every_format_can_be_read_again() {
        let folder = std::env::temp_dir().join(format!("shadowcut-sound-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        for format in [SoundFormat::Mp3, SoundFormat::M4a, SoundFormat::Wav] {
            // The second one must be converted when it is read.
            for rate in [RATE, 44_100] {
                let path = folder.join("sound").with_extension(format.extension());
                let mut file = SoundFile::create(&path, format, rate, 2).unwrap();
                for part in tone(rate, 2 * rate as usize).chunks(9_600) {
                    file.write(part).unwrap();
                }
                file.finish().unwrap();
                let (length, samples) = read(&path);
                let name = format!("{format:?} at {rate}");
                assert!((length - 2_000_000).abs() < 60_000, "{name}: {length}");
                let frames = samples.len() as i64 / 2;
                assert!((frames - 96_000).abs() < 3_000, "{name}: {frames}");
                assert!((loudness(&samples, 0) - 0.4).abs() < 0.03, "{name}");
                assert!((loudness(&samples, 1) - 0.2).abs() < 0.03, "{name}");
            }
        }
        std::fs::remove_dir_all(folder).unwrap();
    }
}
