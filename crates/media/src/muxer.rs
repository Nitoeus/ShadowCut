use std::ffi::{CStr, CString, c_int};
use std::path::Path;
use std::ptr::{self, NonNull};

use ffmpeg_sys_next as ff;

use crate::error::{MediaError, Result, check};
use crate::ffmpeg::{Packet, rational};
use crate::mp4_index::Mp4Index;
use crate::packet::EncodedPacket;
use crate::track_format::TrackFormat;

/// The first track of every file.
const VIDEO_TRACK: usize = 0;
/// Marks the track that contains all other sounds. Its title is translated, so
/// it would not tell.
pub(crate) const MIX_HANDLER: &str = "ShadowCut: all sounds";

/// Writes an MP4 file with one video track and any number of audio tracks.
///
/// The file stays playable after a crash, because it is written in fragments
/// that become a regular MP4 at the end.
pub struct Mp4Writer {
    context: NonNull<ff::AVFormatContext>,
    /// Ticks per second of the packets of each track.
    rates: Vec<u32>,
    packet: Packet,
    started: bool,
    index: Mp4Index,
}

// SAFETY: the context is only used through `&mut`, so by one thread at a time.
unsafe impl Send for Mp4Writer {}

impl Mp4Writer {
    /// Creates a file with the given tracks, in this order.
    pub fn create(path: &Path, tracks: &[TrackFormat]) -> Result<Self> {
        let mut writer = Self::open(path)?;
        for track in tracks {
            writer.add_track(track)?;
        }
        writer.write_header()?;
        Ok(writer)
    }

    /// Adds a packet to a track. Packets of one track must be in order.
    pub fn write(&mut self, track: usize, encoded: &EncodedPacket<'_>) -> Result<()> {
        let size = c_int::try_from(encoded.data.len())
            .map_err(|_| MediaError::OutOfMemory("write to the video file"))?;
        let packet = self.packet.as_ptr();
        // SAFETY: the new packet holds exactly `size` bytes, the track belongs to
        // this context, and FFmpeg empties the packet for reuse.
        unsafe {
            check(ff::av_new_packet(packet, size), "write to the video file")?;
            ptr::copy_nonoverlapping(encoded.data.as_ptr(), (*packet).data, encoded.data.len());
            (*packet).pts = encoded.pts;
            (*packet).dts = encoded.dts;
            (*packet).duration = encoded.duration;
            if encoded.keyframe {
                (*packet).flags |= ff::AV_PKT_FLAG_KEY as c_int;
            }
            let stream = *(*self.context.as_ptr()).streams.add(track);
            let time_base = rational(1, self.rates[track]);
            ff::av_packet_rescale_ts(packet, time_base, (*stream).time_base);
            (*packet).stream_index = track as c_int;
            let code = ff::av_interleaved_write_frame(self.context.as_ptr(), packet);
            check(code, "write to the video file")?;
        }
        if track == VIDEO_TRACK && encoded.keyframe {
            self.index.catch_up()?;
        }
        Ok(())
    }

    /// Completes the file.
    pub fn finish(mut self) -> Result<()> {
        self.complete()
    }

    fn open(path: &Path) -> Result<Self> {
        let invalid = || MediaError::InvalidPath(path.to_owned());
        let url = CString::new(path.to_str().ok_or_else(invalid)?).map_err(|_| invalid())?;
        // FFmpeg opens the same file below, and both may use it together.
        let index = Mp4Index::create(path)?;
        let mut context = ptr::null_mut();
        // Errors are returned to the caller, so FFmpeg need not print statistics.
        unsafe { ff::av_log_set_level(ff::AV_LOG_ERROR) };
        // SAFETY: FFmpeg fills in the context, and `url` outlives both calls.
        unsafe {
            check(
                ff::avformat_alloc_output_context2(
                    &mut context,
                    ptr::null_mut(),
                    c"mp4".as_ptr(),
                    url.as_ptr(),
                ),
                "prepare the video file",
            )?;
        }
        let writer = Self {
            context: NonNull::new(context)
                .ok_or(MediaError::OutOfMemory("prepare the video file"))?,
            rates: Vec::new(),
            packet: Packet::new()?,
            started: false,
            index,
        };
        let code = unsafe {
            ff::avio_open(
                &mut (*writer.context.as_ptr()).pb,
                url.as_ptr(),
                ff::AVIO_FLAG_WRITE as c_int,
            )
        };
        check(code, "create the video file")?;
        Ok(writer)
    }

    fn add_track(&mut self, track: &TrackFormat) -> Result<()> {
        // SAFETY: the context is valid, and FFmpeg owns the new stream.
        unsafe {
            let stream = ff::avformat_new_stream(self.context.as_ptr(), ptr::null());
            if stream.is_null() {
                return Err(MediaError::OutOfMemory("add a track"));
            }
            let parameters = (*stream).codecpar;
            check(
                ff::avcodec_parameters_copy(parameters, track.as_ptr()),
                "add a track",
            )?;
            (*stream).time_base = rational(1, track.ticks_per_second());
            if (*parameters).codec_id == ff::AVCodecID::AV_CODEC_ID_HEVC {
                // Many players and editors only accept HEVC under this tag.
                (*parameters).codec_tag = u32::from_le_bytes(*b"hvc1");
            }
            if let Some(name) = track.name() {
                let handler = if track.is_mix() { MIX_HANDLER } else { name };
                set_names(stream, name, handler)?;
            }
        }
        self.rates.push(track.ticks_per_second());
        Ok(())
    }

    fn write_header(&mut self) -> Result<()> {
        let mut options = ptr::null_mut();
        // SAFETY: FFmpeg copies the strings and leaves unused options to free.
        unsafe {
            let set = |options: &mut *mut ff::AVDictionary, key: &CStr, value: &CStr| {
                check(
                    ff::av_dict_set(options, key.as_ptr(), value.as_ptr(), 0),
                    "configure the video file",
                )
            };
            // The rest of the file is described by fragments alone, because an
            // index in memory would grow by 80 MB per hour.
            set(
                &mut options,
                c"movflags",
                c"+empty_moov+default_base_moof+skip_trailer",
            )?;
            // Microseconds of video held in memory, and lost at most in a crash.
            set(&mut options, c"frag_duration", c"500000")?;
            let code = ff::avformat_write_header(self.context.as_ptr(), &mut options);
            ff::av_dict_free(&mut options);
            check(code, "write the video file header")?;
        }
        self.started = true;
        Ok(())
    }

    fn complete(&mut self) -> Result<()> {
        if !std::mem::take(&mut self.started) {
            return Ok(());
        }
        // SAFETY: the header was written, and nothing is written afterwards.
        let (written, closed) = unsafe {
            (
                ff::av_write_trailer(self.context.as_ptr()),
                ff::avio_closep(&mut (*self.context.as_ptr()).pb),
            )
        };
        check(written, "complete the video file")?;
        check(closed, "complete the video file")?;
        Ok(self.index.complete()?)
    }
}

impl Drop for Mp4Writer {
    fn drop(&mut self) {
        // Reached with an open file only while another error is being reported.
        let _ = self.complete();
        unsafe {
            ff::avio_closep(&mut (*self.context.as_ptr()).pb);
            ff::avformat_free_context(self.context.as_ptr());
        }
    }
}

/// # Safety
/// `stream` must be valid.
unsafe fn set_names(stream: *mut ff::AVStream, title: &str, handler: &str) -> Result<()> {
    for (key, name) in [(c"title", title), (c"handler_name", handler)] {
        // Track names come from program names, so a NUL cannot be ruled out.
        let name = CString::new(name.replace('\0', "")).expect("NUL characters were removed");
        let code =
            unsafe { ff::av_dict_set(&mut (*stream).metadata, key.as_ptr(), name.as_ptr(), 0) };
        check(code, "name a track")?;
    }
    Ok(())
}
