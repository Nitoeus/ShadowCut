use std::ffi::{CStr, CString};
use std::path::Path;
use std::ptr::{self, NonNull};

use ffmpeg_sys_next as ff;

use crate::error::{MediaError, Result, check};
use crate::ffmpeg::Packet;
use crate::muxer::MIX_HANDLER;
use crate::packet::EncodedPacket;
use crate::rotation::{quarter_turns, turned};
use crate::settings::VideoCodec;
use crate::track_format::TrackFormat;

/// Names that FFmpeg writes for tracks without a name.
const NO_NAMES: [&str; 2] = ["VideoHandler", "SoundHandler"];

/// Reads the encoded packets of a video file.
pub struct MediaReader {
    context: NonNull<ff::AVFormatContext>,
    packet: Packet,
}

// SAFETY: the context is only used through `&mut`, or read without changes.
unsafe impl Send for MediaReader {}

/// One picture in the index of a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameInfo {
    /// When it is decoded, in ticks of its track. It is shown at the same time,
    /// unless [`MediaReader::reorders_pictures`].
    pub ticks: i64,
    pub is_keyframe: bool,
    pub size: u32,
}

impl MediaReader {
    pub fn open(path: &Path) -> Result<Self> {
        let invalid = || MediaError::InvalidPath(path.to_owned());
        let url = CString::new(path.to_str().ok_or_else(invalid)?).map_err(|_| invalid())?;
        let mut context = ptr::null_mut();
        // SAFETY: FFmpeg fills in the context and frees it again on failure.
        let code = unsafe {
            ff::av_log_set_level(ff::AV_LOG_ERROR);
            ff::avformat_open_input(&mut context, url.as_ptr(), ptr::null(), ptr::null_mut())
        };
        check(code, "open the video file")?;
        let reader = Self {
            context: NonNull::new(context).ok_or(MediaError::OutOfMemory("open the video file"))?,
            packet: Packet::new()?,
        };
        if !reader.is_described() {
            let code =
                unsafe { ff::avformat_find_stream_info(reader.context.as_ptr(), ptr::null_mut()) };
            check(code, "examine the file")?;
        }
        Ok(reader)
    }

    /// Whether the start of the file tells everything about its tracks. Only MP4
    /// files do that, and older codecs keep the size or the colors to themselves.
    fn is_described(&self) -> bool {
        let is_known = |track| {
            matches!(
                self.codec(track),
                ff::AVCodecID::AV_CODEC_ID_H264
                    | ff::AVCodecID::AV_CODEC_ID_HEVC
                    | ff::AVCodecID::AV_CODEC_ID_AV1
            )
        };
        self.is_mp4() && self.video_track().is_none_or(is_known)
    }

    fn is_mp4(&self) -> bool {
        // SAFETY: an open context has a format, whose name ends with a NUL.
        let name = unsafe { CStr::from_ptr((*(*self.context.as_ptr()).iformat).name) };
        name.to_bytes().starts_with(b"mov,")
    }

    /// The moving picture. The cover of a song is none.
    pub fn video_track(&self) -> Option<usize> {
        let is_cover = |track: &usize| {
            // SAFETY: the stream belongs to this context.
            let disposition = unsafe { (*self.stream(*track)).disposition };
            disposition & ff::AV_DISPOSITION_ATTACHED_PIC != 0
        };
        self.tracks_of(ff::AVMediaType::AVMEDIA_TYPE_VIDEO)
            .find(|track| !is_cover(track))
    }

    pub fn audio_tracks(&self) -> Vec<usize> {
        self.tracks_of(ff::AVMediaType::AVMEDIA_TYPE_AUDIO)
            .collect()
    }

    /// The tracks with one sound each. Recordings start with a track that mixes
    /// all of them, which would play everything twice.
    pub fn separate_sounds(&self) -> Vec<usize> {
        without_mix(self.audio_tracks(), |track| self.is_mix(track))
    }

    fn is_mix(&self, track: usize) -> bool {
        self.metadata(track, c"handler_name").as_deref() == Some(MIX_HANDLER)
    }

    /// The length of the longest track in microseconds.
    pub fn length(&self) -> i64 {
        let longest = self.longest_track();
        if longest > 0 {
            return longest;
        }
        // Some files only tell the length as a whole.
        // SAFETY: the context is valid.
        unsafe { (*self.context.as_ptr()).duration.max(0) }
    }

    fn longest_track(&self) -> i64 {
        self.streams()
            .iter()
            .enumerate()
            // SAFETY: the streams belong to this context.
            .map(|(track, &stream)| self.micros(track, unsafe { (*stream).duration }.max(0)))
            .max()
            .unwrap_or(0)
    }

    /// The name of a track, if it has a real one.
    pub fn name(&self, track: usize) -> Option<String> {
        [c"title", c"handler_name"].iter().find_map(|key| {
            let name = self.metadata(track, key)?;
            (!name.is_empty() && !NO_NAMES.contains(&name.as_str())).then_some(name)
        })
    }

    fn metadata(&self, track: usize, key: &CStr) -> Option<String> {
        // SAFETY: the stream belongs to this context, and values end with a NUL.
        unsafe {
            let metadata = (*self.stream(track)).metadata;
            let entry = ff::av_dict_get(metadata, key.as_ptr(), ptr::null(), 0);
            let value = CStr::from_ptr(entry.as_ref()?.value);
            Some(value.to_string_lossy().into_owned())
        }
    }

    /// Describes a track for a decoder, or for copying it to another file.
    pub fn format(&self, track: usize) -> Result<TrackFormat> {
        // SAFETY: the stream belongs to this context.
        unsafe {
            let stream = self.stream(track);
            TrackFormat::from_parameters((*stream).codecpar, (*stream).time_base, self.name(track))
        }
    }

    /// Returns `None` for formats that cannot be written again.
    pub fn video_codec(&self, track: usize) -> Option<VideoCodec> {
        match self.codec(track) {
            ff::AVCodecID::AV_CODEC_ID_H264 => Some(VideoCodec::H264),
            ff::AVCodecID::AV_CODEC_ID_HEVC => Some(VideoCodec::Hevc),
            _ => None,
        }
    }

    fn codec(&self, track: usize) -> ff::AVCodecID {
        // SAFETY: the stream belongs to this context.
        unsafe { (*(*self.stream(track)).codecpar).codec_id }
    }

    /// Width and height of the upright picture.
    pub fn size(&self, track: usize) -> (u32, u32) {
        // SAFETY: the stream belongs to this context.
        let parameters = unsafe { &*(*self.stream(track)).codecpar };
        let stored = (
            parameters.width.max(0) as u32,
            parameters.height.max(0) as u32,
        );
        turned(stored, unsafe { quarter_turns(parameters) })
    }

    /// Lists all pictures of a track without reading them.
    pub fn frames(&self, track: usize) -> Vec<FrameInfo> {
        let stream = self.stream(track);
        // SAFETY: the entries are valid until the next call that reads.
        unsafe {
            (0..ff::avformat_index_get_entries_count(stream))
                .filter_map(|index| ff::avformat_index_get_entry(stream, index).as_ref())
                .map(|entry| FrameInfo {
                    ticks: entry.timestamp,
                    is_keyframe: entry.flags() & ff::AVINDEX_KEYFRAME != 0,
                    size: entry.size().max(0) as u32,
                })
                .collect()
        }
    }

    /// Reads nothing but these tracks from now on.
    pub fn select(&mut self, tracks: &[usize]) {
        for (track, &stream) in self.streams().iter().enumerate() {
            let discard = if tracks.contains(&track) {
                ff::AVDiscard::AVDISCARD_DEFAULT
            } else {
                ff::AVDiscard::AVDISCARD_ALL
            };
            // SAFETY: the stream belongs to this context.
            unsafe { (*stream).discard = discard };
        }
    }

    /// Continues at the last position up to `ticks` where decoding can start.
    pub fn seek(&mut self, track: usize, ticks: i64) -> Result<()> {
        let code = unsafe {
            ff::av_seek_frame(
                self.context.as_ptr(),
                track as i32,
                ticks,
                ff::AVSEEK_FLAG_BACKWARD,
            )
        };
        check(code, "find a position in the video file").map(drop)
    }

    /// Reads the next packet and returns its track, or `None` at the end.
    pub fn read(&mut self) -> Result<Option<usize>> {
        let packet = self.packet.as_ptr();
        // SAFETY: both objects are valid, and the old content is released first.
        let code = unsafe {
            ff::av_packet_unref(packet);
            ff::av_read_frame(self.context.as_ptr(), packet)
        };
        if code == ff::AVERROR_EOF {
            return Ok(None);
        }
        check(code, "read the video file")?;
        Ok(Some(unsafe { (*packet).stream_index } as usize))
    }

    /// The packet that was read last.
    pub fn packet(&self) -> EncodedPacket<'_> {
        EncodedPacket::new(&self.packet)
    }

    /// When the packet that was read last starts, in ticks of its track. Some
    /// files do not tell.
    pub fn packet_ticks(&self) -> Option<i64> {
        // SAFETY: the packet is valid.
        known_ticks(unsafe { (*self.packet.as_ptr()).pts })
    }

    /// Where the track of the last packet starts, in its ticks. Encoders put a
    /// short pause before music.
    pub(crate) fn first_ticks(&self) -> i64 {
        if self.is_mp4() {
            return 0;
        }
        // SAFETY: the packet belongs to a stream of this context.
        let start = unsafe {
            let track = (*self.packet.as_ptr()).stream_index;
            (*self.stream(track as usize)).start_time
        };
        known_ticks(start).unwrap_or(0).max(0)
    }

    pub(crate) fn raw_packet(&self) -> &Packet {
        &self.packet
    }

    fn micros(&self, track: usize, ticks: i64) -> i64 {
        const MICROS: ff::AVRational = ff::AVRational {
            num: 1,
            den: 1_000_000,
        };
        // SAFETY: the stream belongs to this context.
        unsafe { ff::av_rescale_q(ticks, (*self.stream(track)).time_base, MICROS) }
    }

    fn tracks_of(&self, kind: ff::AVMediaType) -> impl Iterator<Item = usize> {
        self.streams()
            .iter()
            .enumerate()
            // SAFETY: the streams belong to this context.
            .filter(move |&(_, &stream)| unsafe { (*(*stream).codecpar).codec_type } == kind)
            .map(|(track, _)| track)
    }

    pub(crate) fn stream(&self, track: usize) -> *mut ff::AVStream {
        self.streams()[track]
    }

    fn streams(&self) -> &[*mut ff::AVStream] {
        // SAFETY: the context owns this many streams while it is borrowed.
        unsafe {
            let context = self.context.as_ref();
            if context.nb_streams == 0 {
                return &[];
            }
            std::slice::from_raw_parts(context.streams, context.nb_streams as usize)
        }
    }
}

impl Drop for MediaReader {
    fn drop(&mut self) {
        let mut context = self.context.as_ptr();
        unsafe { ff::avformat_close_input(&mut context) };
    }
}

/// Leaves the mix out, unless there is nothing else to play.
fn without_mix(tracks: Vec<usize>, is_mix: impl Fn(usize) -> bool) -> Vec<usize> {
    let single: Vec<_> = tracks.iter().copied().filter(|&t| !is_mix(t)).collect();
    if single.is_empty() { tracks } else { single }
}

pub(crate) fn known_ticks(ticks: i64) -> Option<i64> {
    (ticks != ff::AV_NOPTS_VALUE).then_some(ticks)
}

/// The lowest frame rate that has a place for every picture, up to `highest`.
///
/// Recordings leave out pictures that did not change, so counting them would
/// give a rate that is too low.
pub fn frame_rate(frames: &[FrameInfo], ticks_per_second: u32, highest: u32) -> u32 {
    let common = frames
        .windows(2)
        .map(|pair| (pair[1].ticks - pair[0].ticks).unsigned_abs())
        .fold(0, greatest_common_divisor);
    if common == 0 {
        return highest;
    }
    let rate = (u64::from(ticks_per_second) + common / 2) / common;
    rate.clamp(1, highest.into()) as u32
}

fn greatest_common_divisor(a: u64, b: u64) -> u64 {
    if b == 0 {
        a
    } else {
        greatest_common_divisor(b, a % b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frames(ticks: &[i64]) -> Vec<FrameInfo> {
        ticks
            .iter()
            .map(|&ticks| FrameInfo {
                ticks,
                is_keyframe: false,
                size: 1,
            })
            .collect()
    }

    #[test]
    fn plays_the_mix_only_when_it_is_alone() {
        assert_eq!(without_mix(vec![1, 2, 3], |track| track == 1), [2, 3]);
        assert_eq!(without_mix(vec![1, 2], |_| false), [1, 2]);
        assert_eq!(without_mix(vec![1], |_| true), [1]);
    }

    #[test]
    fn finds_the_rate_despite_missing_pictures() {
        // 15360 ticks per second and 128 ticks per picture are 120 FPS.
        assert_eq!(frame_rate(&frames(&[0, 256, 640, 1024]), 15_360, 240), 120);
        assert_eq!(frame_rate(&frames(&[0, 256, 512]), 15_360, 240), 60);
    }

    #[test]
    fn limits_the_rate_of_irregular_files() {
        assert_eq!(frame_rate(&frames(&[0, 33, 67, 100]), 1000, 240), 240);
        assert_eq!(frame_rate(&frames(&[0]), 1000, 60), 60);
    }
}
