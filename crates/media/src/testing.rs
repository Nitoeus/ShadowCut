//! Small video files for tests. They need no graphics card, because FFmpeg has
//! an encoder of its own for MPEG-4.

use std::path::{Path, PathBuf};
use std::ptr;

use ffmpeg_sys_next as ff;

use crate::error::check;
use crate::ffmpeg::{CodecContext, Frame, Packet, rational};
use crate::muxer::Mp4Writer;
use crate::packet::EncodedPacket;
use crate::sound_file::Output;
use crate::track_format::TrackFormat;

const WIDTH: usize = 64;
const HEIGHT: usize = 48;
const FPS: u32 = 30;
const PICTURES: i64 = 24;

/// A temporary folder that disappears after the test.
pub struct Folder(PathBuf);

impl Folder {
    pub fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("shadowcut-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }

    pub fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        // Only temporary files would stay.
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A bright square that moves over a dark picture.
pub struct TestVideo {
    format: TrackFormat,
    packets: Vec<Stored>,
}

struct Stored {
    data: Vec<u8>,
    pts: i64,
    dts: i64,
    is_keyframe: bool,
}

impl TestVideo {
    /// `b_frames` is how many pictures in a row wait for one that is shown later.
    pub fn encode(b_frames: i32) -> Self {
        let (mut context, encoder) = CodecContext::for_encoder(c"mpeg4", "MPEG-4").unwrap();
        // SAFETY: the context is valid and not opened yet.
        unsafe {
            let raw = context.as_ptr();
            (*raw).width = WIDTH as i32;
            (*raw).height = HEIGHT as i32;
            (*raw).pix_fmt = ff::AVPixelFormat::AV_PIX_FMT_YUV420P;
            (*raw).time_base = rational(1, FPS);
            (*raw).gop_size = 12;
            (*raw).max_b_frames = b_frames;
            (*raw).flags |= ff::AV_CODEC_FLAG_GLOBAL_HEADER as i32;
            check(ff::avcodec_open2(raw, encoder, ptr::null_mut()), "start").unwrap();
        }
        let mut packets = Vec::new();
        for number in 0..=PICTURES {
            let picture = (number < PICTURES).then(|| picture(number));
            let raw = picture.as_ref().map_or(ptr::null_mut(), Frame::as_ptr);
            // SAFETY: the picture is one of this encoder, or null at the end.
            unsafe { context.send(raw) }.unwrap();
            let mut packet = Packet::new().unwrap();
            while context.receive(&mut packet).unwrap() {
                let encoded = EncodedPacket::new(&packet);
                packets.push(Stored {
                    data: encoded.data.to_vec(),
                    pts: encoded.pts,
                    dts: encoded.dts,
                    is_keyframe: encoded.keyframe,
                });
            }
        }
        Self {
            format: TrackFormat::new(&context, None).unwrap(),
            packets,
        }
    }

    /// Stores it like ShadowCut does.
    pub fn save(&self, path: &Path) {
        let mut writer = Mp4Writer::create(path, std::slice::from_ref(&self.format)).unwrap();
        for packet in self.packets() {
            writer.write(0, &packet).unwrap();
        }
        writer.finish().unwrap();
    }

    /// Stores it like many other programs do.
    pub fn save_with_ffmpeg(&self, path: &Path) {
        let mut output = Output::create(path, c"mp4", &self.format).unwrap();
        for packet in self.packets() {
            output.write(&packet).unwrap();
        }
        output.finish().unwrap();
    }

    /// Notes that players must turn it to the right, like phones do.
    pub fn turned(self, turns: u8) -> Self {
        let parameters = self.format.as_ptr().cast_mut();
        // SAFETY: nobody else uses the parameters, and the new entry has room for
        // nine numbers.
        unsafe {
            let entry = ff::av_packet_side_data_new(
                &mut (*parameters).coded_side_data,
                &mut (*parameters).nb_coded_side_data,
                ff::AVPacketSideDataType::AV_PKT_DATA_DISPLAYMATRIX,
                size_of::<[i32; 9]>(),
                0,
            );
            ff::av_display_rotation_set((*entry).data.cast(), f64::from(turns) * 90.0);
        }
        self
    }

    /// Width and height as they are stored.
    pub fn size(&self) -> (u32, u32) {
        (WIDTH as u32, HEIGHT as u32)
    }

    /// When the pictures are shown, in microseconds.
    pub fn times(&self) -> Vec<i64> {
        let mut times: Vec<_> = self
            .packets
            .iter()
            .map(|packet| self.format.micros(packet.pts))
            .collect();
        times.sort_unstable();
        times
    }

    fn packets(&self) -> impl Iterator<Item = EncodedPacket<'_>> {
        self.packets.iter().map(|packet| EncodedPacket {
            data: &packet.data,
            pts: packet.pts,
            dts: packet.dts,
            duration: 1,
            keyframe: packet.is_keyframe,
        })
    }
}

fn picture(number: i64) -> Frame {
    let frame = Frame::new().unwrap();
    // SAFETY: FFmpeg allocates the three planes, with this many bytes per row.
    unsafe {
        let raw = frame.as_ptr();
        (*raw).width = WIDTH as i32;
        (*raw).height = HEIGHT as i32;
        (*raw).format = ff::AVPixelFormat::AV_PIX_FMT_YUV420P as i32;
        (*raw).pts = number;
        check(ff::av_frame_get_buffer(raw, 0), "hold a picture").unwrap();
        for (plane, height) in [HEIGHT, HEIGHT / 2, HEIGHT / 2].into_iter().enumerate() {
            let width = (*raw).linesize[plane] as usize;
            let pixels = std::slice::from_raw_parts_mut((*raw).data[plane], width * height);
            pixels.fill(if plane == 0 { 40 } else { 128 });
            if plane == 0 {
                let left = number as usize * 2;
                for row in pixels.chunks_mut(width).skip(16).take(16) {
                    row[left..left + 16].fill(200);
                }
            }
        }
    }
    frame
}
