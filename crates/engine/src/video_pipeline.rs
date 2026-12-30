use std::sync::mpsc;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use shadowcut_capture::{
    CaptureError, CaptureOptions, CaptureSession, Display, FramePacer, GpuDevice,
};
use shadowcut_media::{ColorConverter, GpuFramePool, TrackFormat, VideoEncoder, VideoSettings};

use crate::error::{EngineError, Result};
use crate::intake::{BATCH_SIZE, Intake};
use crate::outputs::Outputs;
use crate::video_encoding::encode_frames;

/// Converted frames that may wait for the encoder.
const QUEUE_LENGTH: usize = 3 * BATCH_SIZE;

/// How the frame slots of a recording were used.
#[derive(Clone, Copy, Debug, Default)]
pub struct FrameCounts {
    /// Frames that went to the encoder.
    pub recorded: u64,
    /// Frames lost because the encoder could not keep up.
    pub dropped: u64,
    first_slot: Option<u64>,
    last_slot: u64,
}

impl FrameCounts {
    /// Slots between the first and last frame.
    pub fn slots(&self) -> u64 {
        self.first_slot
            .map_or(0, |first| self.last_slot + 1 - first)
    }

    /// The part of these counts that happened after `earlier`.
    pub fn since(&self, earlier: &Self) -> Self {
        Self {
            recorded: self.recorded - earlier.recorded,
            dropped: self.dropped - earlier.dropped,
            first_slot: Some(earlier.last_slot + 1),
            last_slot: self.last_slot,
        }
    }

    /// Slots without a frame. A still screen also leaves slots empty.
    pub fn skipped(&self) -> u64 {
        self.slots().saturating_sub(self.recorded)
    }

    pub(crate) fn note(&mut self, slot: u64, recorded: bool) {
        self.first_slot.get_or_insert(slot);
        self.last_slot = slot;
        if recorded {
            self.recorded += 1;
        } else {
            self.dropped += 1;
        }
    }
}

/// Everything video needs, before any frame is captured.
pub(crate) struct PreparedVideo {
    settings: VideoSettings,
    pool: GpuFramePool,
    converter: ColorConverter,
    encoder: VideoEncoder,
}

pub(crate) struct VideoPipeline {
    capture: CaptureSession,
    encoding: JoinHandle<shadowcut_media::Result<()>>,
    counts: Arc<Mutex<FrameCounts>>,
}

impl VideoPipeline {
    pub fn is_running(&self) -> bool {
        self.capture.is_running() && !self.encoding.is_finished()
    }

    pub fn counts(&self) -> FrameCounts {
        *lock(&self.counts)
    }

    /// Stops capturing, then encodes the frames still in the queue.
    pub fn stop(self) -> Result<FrameCounts> {
        let had_monitor = self.capture.is_running();
        // Dropping the session also drops the queue's sender, which ends encoding.
        drop(self.capture);
        self.encoding
            .join()
            .map_err(|_| EngineError::ThreadCrashed("video"))??;
        if !had_monitor {
            return Err(CaptureError::MonitorMissing.into());
        }
        Ok(*lock(&self.counts))
    }
}

impl PreparedVideo {
    pub fn new(gpu: &GpuDevice, settings: &VideoSettings) -> Result<Self> {
        let (width, height) = (settings.width, settings.height);
        let pool = GpuFramePool::new(&gpu.device, width, height)?;
        Ok(Self {
            settings: *settings,
            converter: ColorConverter::new(&gpu.device, &gpu.context, width, height)?,
            encoder: VideoEncoder::new(settings, &pool)?,
            pool,
        })
    }

    pub fn format(&self) -> Result<TrackFormat> {
        Ok(self.encoder.format()?)
    }

    pub fn start(
        self,
        gpu: &GpuDevice,
        display: &Display,
        show_cursor: bool,
        start: Duration,
        outputs: &Outputs,
    ) -> Result<VideoPipeline> {
        let (queue, frames) = mpsc::sync_channel(QUEUE_LENGTH);
        let counts = Arc::new(Mutex::new(FrameCounts::default()));
        let fps = self.settings.fps;
        let intake = Arc::new(Mutex::new(Intake {
            pacer: FramePacer::new(fps, start),
            pool: self.pool,
            converter: self.converter,
            queue,
            counts: Arc::clone(&counts),
            waiting: Vec::with_capacity(BATCH_SIZE),
        }));
        let (encoder, outputs) = (self.encoder, outputs.clone());
        let for_encoding = Arc::downgrade(&intake);
        let encoding = std::thread::spawn(move || {
            encode_frames(encoder, fps, &frames, &for_encoding, &outputs)
        });
        let options = CaptureOptions {
            min_update_interval: display.min_update_interval(fps),
            show_cursor,
            held_frames: BATCH_SIZE as u32,
        };
        let capture = CaptureSession::start(gpu, display, options, move |frame| {
            lock(&intake).accept(frame);
        })?;
        Ok(VideoPipeline {
            capture,
            encoding,
            counts,
        })
    }
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_empty_slots_between_frames() {
        let mut counts = FrameCounts::default();
        for (slot, recorded) in [(3, true), (4, true), (6, true), (7, false)] {
            counts.note(slot, recorded);
        }
        assert_eq!((counts.slots(), counts.skipped()), (5, 2));
        assert_eq!((counts.recorded, counts.dropped), (3, 1));
    }

    #[test]
    fn separates_a_later_period() {
        let mut counts = FrameCounts::default();
        counts.note(0, true);
        counts.note(9, true);
        let earlier = counts;
        counts.note(10, true);
        counts.note(12, true);
        let later = counts.since(&earlier);
        assert_eq!((later.slots(), later.skipped()), (3, 1));
    }

    #[test]
    fn reports_nothing_without_frames() {
        let counts = FrameCounts::default();
        assert_eq!((counts.slots(), counts.skipped()), (0, 0));
    }
}
