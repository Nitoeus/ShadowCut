use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Mutex, Weak};
use std::time::Duration;

use shadowcut_media::{GpuFrame, VideoEncoder};

use crate::VIDEO_TRACK;
use crate::intake::Intake;
use crate::outputs::Outputs;
use crate::video_pipeline::lock;

/// Windows only delivers a frame when something on the screen changes. After
/// this time without one, the last picture is encoded again. Otherwise a still
/// screen would leave recordings empty. Sound takes longer to arrive, so the
/// end of a recording is never cut off.
const STILL_AFTER: Duration = Duration::from_millis(200);

/// Encodes frames until the capture ends.
///
/// `intake` belongs to the capture. Holding on to it would keep the queue open.
pub(crate) fn encode_frames(
    mut encoder: VideoEncoder,
    fps: u32,
    frames: &Receiver<GpuFrame>,
    intake: &Weak<Mutex<Intake>>,
    outputs: &Outputs,
) -> shadowcut_media::Result<()> {
    let mut last: Option<GpuFrame> = None;
    let mut keyframes = Keyframes::new(fps);
    loop {
        let (mut frame, is_repeated) = match frames.recv_timeout(STILL_AFTER) {
            Ok(frame) => (frame, false),
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => match after_stillness(frames, intake, &mut last) {
                Some(next) => next,
                None => continue,
            },
        };
        let is_overdue = is_repeated && keyframes.are_overdue(frame.slot());
        if outputs.take_keyframe_request() || is_overdue {
            frame.request_keyframe();
        }
        encoder.encode(&frame, |packet| {
            if packet.keyframe {
                keyframes.note(packet.pts);
            }
            outputs.write(VIDEO_TRACK, packet);
        })?;
        last = Some(frame);
    }
    encoder.finish(|packet| outputs.write(VIDEO_TRACK, packet))
}

/// Finds something to encode on a still screen: a frame that waited for others,
/// or else the last picture. The flag tells whether it is repeated.
fn after_stillness(
    frames: &Receiver<GpuFrame>,
    intake: &Weak<Mutex<Intake>>,
    last: &mut Option<GpuFrame>,
) -> Option<(GpuFrame, bool)> {
    let intake = intake.upgrade()?;
    // No new frame can get a slot in the meantime, so the order stays right.
    let mut intake = lock(&intake);
    intake.convert_waiting();
    if let Ok(frame) = frames.try_recv() {
        return Some((frame, false));
    }
    if last.is_none() {
        return None;
    }
    let slot = intake.slot_for_repeat()?;
    let mut frame = last.take()?;
    frame.set_slot(slot);
    Some((frame, true))
}

/// The encoder counts frames between keyframes, not time. On a still screen
/// they would be too far apart for the instant replay.
struct Keyframes {
    fps: i64,
    last: Option<i64>,
}

impl Keyframes {
    fn new(fps: u32) -> Self {
        Self {
            fps: fps.into(),
            last: None,
        }
    }

    fn note(&mut self, slot: i64) {
        self.last = Some(slot);
    }

    /// Whether the last one is a second or more ago.
    fn are_overdue(&self, slot: i64) -> bool {
        self.last.is_none_or(|last| slot - last >= self.fps)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_still_screen_gets_a_keyframe_every_second() {
        let mut keyframes = Keyframes::new(60);
        assert!(keyframes.are_overdue(0));
        keyframes.note(100);
        assert!(!keyframes.are_overdue(159));
        assert!(keyframes.are_overdue(160));
    }
}
