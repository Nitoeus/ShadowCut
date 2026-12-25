use crate::ffmpeg::Packet;

/// One encoded piece of video or sound. Times count in ticks of its track.
#[derive(Clone, Copy, Debug)]
pub struct EncodedPacket<'a> {
    pub data: &'a [u8],
    pub pts: i64,
    pub dts: i64,
    pub duration: i64,
    /// Playback can start here.
    pub keyframe: bool,
}

impl<'a> EncodedPacket<'a> {
    pub(crate) fn new(packet: &'a Packet) -> Self {
        // SAFETY: the packet owns `size` bytes for as long as it is borrowed.
        unsafe {
            let raw = &*packet.as_ptr();
            Self {
                data: std::slice::from_raw_parts(raw.data, raw.size as usize),
                pts: raw.pts,
                dts: raw.dts,
                duration: raw.duration,
                keyframe: raw.flags & ffmpeg_sys_next::AV_PKT_FLAG_KEY != 0,
            }
        }
    }

    /// The same packet, `ticks` earlier.
    pub fn earlier_by(self, ticks: i64) -> Self {
        Self {
            pts: self.pts - ticks,
            dts: self.dts - ticks,
            ..self
        }
    }
}
