use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use shadowcut_capture::{Frame, FramePacer};
use shadowcut_media::{ColorConverter, GpuFrame, GpuFramePool};
use shadowcut_platform::time_since_boot;

use crate::video_pipeline::{FrameCounts, lock};

/// Frames that are converted together. Switching the graphics card between the
/// game and the converter costs the game more than the conversion itself.
pub(crate) const BATCH_SIZE: usize = 4;
/// Windows may still deliver a frame that it composed this long ago. A repeated
/// picture must not take its slot.
const DELIVERY_TIME: Duration = Duration::from_millis(100);

/// Picks, converts and queues captured frames without ever blocking.
pub(crate) struct Intake {
    pub pacer: FramePacer,
    pub pool: GpuFramePool,
    pub converter: ColorConverter,
    pub queue: SyncSender<GpuFrame>,
    pub counts: Arc<Mutex<FrameCounts>>,
    /// Captured frames and their slots, until a batch is complete.
    pub waiting: Vec<(Frame, u64)>,
}

impl Intake {
    pub fn accept(&mut self, frame: Frame) {
        let Some(slot) = self.pacer.slot(frame.timestamp) else {
            return;
        };
        self.waiting.push((frame, slot));
        if self.waiting.len() >= BATCH_SIZE {
            self.convert_waiting();
        }
    }

    /// Queues what there is, because a still screen never completes a batch.
    pub fn convert_waiting(&mut self) {
        let waiting = std::mem::take(&mut self.waiting);
        if waiting.is_empty() {
            return;
        }
        let converted: Vec<_> = waiting
            .iter()
            .map(|(frame, slot)| (*slot, self.convert(frame, *slot)))
            .collect();
        self.converter.submit();
        // The conversions are on their way, so Windows may reuse the buffers.
        drop(waiting);
        for (slot, frame) in converted {
            // Fails when the queue is full or encoding has stopped with an error.
            let recorded = frame.is_some_and(|frame| self.queue.try_send(frame).is_ok());
            lock(&self.counts).note(slot, recorded);
        }
    }

    /// Takes a slot for showing the last picture again.
    pub fn slot_for_repeat(&mut self) -> Option<u64> {
        self.pacer
            .slot(time_since_boot().saturating_sub(DELIVERY_TIME))
    }

    /// Returns `None` if there is no video memory left or the conversion fails.
    fn convert(&mut self, frame: &Frame, slot: u64) -> Option<GpuFrame> {
        let mut converted = self.pool.acquire().ok()?;
        self.converter.convert(&frame.texture, &converted).ok()?;
        converted.set_slot(slot);
        Some(converted)
    }
}

impl Drop for Intake {
    fn drop(&mut self) {
        // The recording ended in the middle of a batch.
        self.convert_waiting();
    }
}
