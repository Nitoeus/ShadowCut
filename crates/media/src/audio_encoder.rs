use std::ptr;

use ffmpeg_sys_next as ff;

use crate::error::{Result, check};
use crate::ffmpeg::{CodecContext, Frame, Packet, rational};
use crate::packet::EncodedPacket;
use crate::settings::{AudioCodec, AudioFormat};
use crate::track_format::TrackFormat;

/// Encodes one audio track.
pub struct AudioEncoder {
    context: CodecContext,
    frame: Frame,
    packet: Packet,
    channels: usize,
    frame_size: usize,
    /// Interleaved samples waiting to fill a whole frame.
    pending: Vec<f32>,
    next_pts: i64,
}

impl AudioEncoder {
    /// Encodes to AAC, which every video has.
    pub fn new(format: &AudioFormat) -> Result<Self> {
        Self::with_codec(format, AudioCodec::Aac)
    }

    pub(crate) fn with_codec(format: &AudioFormat, codec: AudioCodec) -> Result<Self> {
        let (context, encoder) = match codec {
            AudioCodec::Aac => CodecContext::for_encoder(c"aac", "AAC"),
            AudioCodec::Mp3 => CodecContext::for_encoder(c"libmp3lame", "MP3"),
        }?;
        let frame = Frame::new()?;
        // SAFETY: context and frame are valid and exclusively owned.
        let frame_size = unsafe {
            let raw = context.as_ptr();
            (*raw).sample_rate = format.sample_rate as i32;
            (*raw).sample_fmt = ff::AVSampleFormat::AV_SAMPLE_FMT_FLTP;
            (*raw).bit_rate = format.bitrate as i64;
            (*raw).time_base = rational(1, format.sample_rate);
            ff::av_channel_layout_default(&mut (*raw).ch_layout, i32::from(format.channels));
            (*raw).flags |= ff::AV_CODEC_FLAG_GLOBAL_HEADER as i32;
            check(
                ff::avcodec_open2(raw, encoder, ptr::null_mut()),
                "start the audio encoder",
            )?;

            let audio = frame.as_ptr();
            (*audio).nb_samples = (*raw).frame_size;
            (*audio).format = (*raw).sample_fmt as i32;
            (*audio).sample_rate = (*raw).sample_rate;
            check(
                ff::av_channel_layout_copy(&mut (*audio).ch_layout, &(*raw).ch_layout),
                "prepare audio memory",
            )?;
            check(ff::av_frame_get_buffer(audio, 0), "prepare audio memory")?;
            (*raw).frame_size as usize
        };
        Ok(Self {
            context,
            frame,
            packet: Packet::new()?,
            channels: usize::from(format.channels),
            frame_size,
            pending: Vec::new(),
            next_pts: 0,
        })
    }

    /// Describes the track under the name shown in players and editors.
    pub fn format(&self, name: &str) -> Result<TrackFormat> {
        TrackFormat::new(&self.context, Some(name))
    }

    pub(crate) fn unnamed_format(&self) -> Result<TrackFormat> {
        TrackFormat::new(&self.context, None)
    }

    /// Adds interleaved samples and encodes every full frame.
    pub fn encode(
        &mut self,
        samples: &[f32],
        mut write: impl FnMut(&EncodedPacket<'_>),
    ) -> Result<()> {
        self.pending.extend_from_slice(samples);
        let block = self.frame_size * self.channels;
        let whole = self.pending.len() / block * block;
        for start in (0..whole).step_by(block) {
            self.encode_block(start, block)?;
            self.drain(&mut write)?;
        }
        self.pending.drain(..whole);
        Ok(())
    }

    /// Pads the last frame with silence and encodes everything still in flight.
    pub fn finish(&mut self, mut write: impl FnMut(&EncodedPacket<'_>)) -> Result<()> {
        if !self.pending.is_empty() {
            let block = self.frame_size * self.channels;
            self.pending.resize(block, 0.0);
            self.encode_block(0, block)?;
            self.pending.clear();
        }
        unsafe { self.context.send(ptr::null()) }?;
        self.drain(&mut write)
    }

    fn encode_block(&mut self, start: usize, length: usize) -> Result<()> {
        let samples = &self.pending[start..start + length];
        let frame = self.frame.as_ptr();
        // SAFETY: the frame owns one plane of `frame_size` samples per channel.
        unsafe {
            check(ff::av_frame_make_writable(frame), "prepare audio memory")?;
            for channel in 0..self.channels {
                let plane = std::slice::from_raw_parts_mut(
                    (*frame).data[channel].cast::<f32>(),
                    self.frame_size,
                );
                let source = samples.iter().skip(channel).step_by(self.channels);
                for (out, sample) in plane.iter_mut().zip(source) {
                    *out = *sample;
                }
            }
            (*frame).pts = self.next_pts;
            self.next_pts += self.frame_size as i64;
            self.context.send(frame)
        }
    }

    fn drain(&mut self, write: &mut impl FnMut(&EncodedPacket<'_>)) -> Result<()> {
        while self.context.receive(&mut self.packet)? {
            write(&EncodedPacket::new(&self.packet));
        }
        Ok(())
    }
}
