use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError, Weak};

use shadowcut_capture::{Display, GpuDevice};
use shadowcut_media::{DecodedFrame, MediaReader, TrackFormat, VideoDecoder};

use crate::error::{EditorError, Result};
use crate::footage::Footage;

/// Connects to the graphics card of the primary monitor.
///
/// Everything that works at the same time shares one connection, because the
/// driver needs a lot of memory for each.
pub(crate) fn graphics_card() -> Result<Arc<GpuDevice>> {
    static SHARED: Mutex<Weak<GpuDevice>> = Mutex::new(Weak::new());
    let mut shared = SHARED.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(gpu) = shared.upgrade() {
        return Ok(gpu);
    }
    let displays = Display::all()?;
    let display = displays.first().ok_or(EditorError::NoGraphicsCard)?;
    let gpu = Arc::new(GpuDevice::for_display(display)?);
    *shared = Arc::downgrade(&gpu);
    Ok(gpu)
}

/// Finds the picture for any time of the footage.
pub(crate) struct VideoSource {
    gpu: Arc<GpuDevice>,
    footage: Footage,
    /// The number of the clip that is open. Others would only cost memory.
    open: usize,
    clip: ClipPictures,
}

impl VideoSource {
    pub fn open(gpu: &Arc<GpuDevice>, footage: &Footage) -> Result<Self> {
        Ok(Self {
            clip: ClipPictures::open(gpu, &footage.clips()[0].path)?,
            gpu: Arc::clone(gpu),
            footage: footage.clone(),
            open: 0,
        })
    }

    pub fn current(&self) -> Option<&DecodedFrame> {
        self.clip.current.as_ref()
    }

    /// Goes to the picture that is visible at a time. Returns whether that is
    /// another one than before.
    pub fn show(&mut self, micros: i64) -> Result<bool> {
        let time = self.open_clip_at(micros)?;
        Ok(self.clip.show(time, None)?.has_changed)
    }

    /// The same, but stops on the way there after `most` pictures. Calling it
    /// again continues. Returns whether the way is complete.
    pub fn approach(&mut self, micros: i64, most: usize) -> Result<bool> {
        let time = self.open_clip_at(micros)?;
        Ok(self.clip.show(time, Some(most))?.has_arrived)
    }

    /// When the current picture starts, in the footage.
    pub fn current_time(&self) -> Option<i64> {
        let time = self.clip.format.micros(self.current()?.ticks());
        Some(self.footage.clips()[self.open].start + time)
    }

    /// Goes to the last picture up to a time where decoding can start.
    pub fn show_keyframe_before(&mut self, micros: i64) -> Result<bool> {
        let time = self.open_clip_at(micros)?;
        let keyframe = self.clip.keyframe_before(time);
        Ok(self.clip.show(keyframe, None)?.has_changed)
    }

    /// When the current picture is replaced, if it is not the last one.
    pub fn next_change(&mut self) -> Result<Option<i64>> {
        let start = self.footage.clips()[self.open].start;
        let next_clip = self.footage.next_video(self.open);

        Ok(self
            .clip
            .next_time()?
            .map(|time| start + time)
            .into_iter()
            .chain(next_clip)
            .min())
    }

    /// Returns the time within the clip.
    fn open_clip_at(&mut self, micros: i64) -> Result<i64> {
        let wanted = self.footage.video_at(micros);
        let clip = &self.footage.clips()[wanted];
        if wanted != self.open {
            self.clip = ClipPictures::open(&self.gpu, &clip.path)?;
            self.open = wanted;
        }
        Ok(micros - clip.start)
    }
}

/// How far the way to a picture was gone.
struct Approach {
    /// The current picture is another one than before.
    has_changed: bool,
    has_arrived: bool,
}

/// Finds the picture for any time of one clip.
///
/// Recordings leave out pictures that did not change, so each one stays visible
/// until the next one.
struct ClipPictures {
    reader: MediaReader,
    track: usize,
    format: TrackFormat,
    decoder: VideoDecoder,
    /// Where decoding can start, in ticks.
    keyframes: Vec<i64>,
    current: Option<DecodedFrame>,
    next: Option<DecodedFrame>,
    /// The end of the file was read.
    is_drained: bool,
}

impl ClipPictures {
    fn open(gpu: &GpuDevice, path: &Path) -> Result<Self> {
        let mut reader = MediaReader::open(path)?;
        let track = reader.video_track().ok_or(EditorError::NoVideo)?;
        reader.select(&[track]);
        let format = reader.format(track)?;
        let keyframes = reader
            .frames(track)
            .iter()
            .filter(|frame| frame.is_keyframe)
            .map(|frame| frame.ticks)
            .collect();
        Ok(Self {
            decoder: VideoDecoder::new(&gpu.device, &format)?,
            reader,
            track,
            format,
            keyframes,
            current: None,
            next: None,
            is_drained: false,
        })
    }

    /// The last time up to `micros` where decoding can start.
    fn keyframe_before(&self, micros: i64) -> i64 {
        self.format
            .micros(self.keyframe_ticks(self.format.ticks(micros)))
    }

    /// When the next picture becomes visible, in microseconds.
    fn next_time(&mut self) -> Result<Option<i64>> {
        self.fill_next()?;
        let next = self.next.as_ref();
        Ok(next.map(|frame| self.format.micros(frame.ticks())))
    }

    /// Goes to the picture that is visible at a time. Returns whether that is
    /// another one than before. Stops on the way after `most` pictures.
    fn show(&mut self, micros: i64, most: Option<usize>) -> Result<Approach> {
        let ticks = self.format.ticks(micros);
        let mut passed = 0;
        if self.is_quicker_from_keyframe(ticks) {
            self.seek(ticks)?;
        }
        loop {
            self.fill_next()?;
            let is_due = |next: &DecodedFrame| next.ticks() <= ticks || self.current.is_none();
            if !self.next.as_ref().is_some_and(is_due) {
                return Ok(Approach {
                    has_changed: passed > 0,
                    has_arrived: true,
                });
            }
            self.current = self.next.take();
            passed += 1;
            if most.is_some_and(|most| passed >= most) {
                return Ok(Approach {
                    has_changed: true,
                    has_arrived: false,
                });
            }
        }
    }

    fn keyframe_ticks(&self, ticks: i64) -> i64 {
        let after = self
            .keyframes
            .partition_point(|&keyframe| keyframe <= ticks);
        after
            .checked_sub(1)
            .map_or(0, |index| self.keyframes[index])
    }

    fn is_quicker_from_keyframe(&self, ticks: i64) -> bool {
        let Some(current) = &self.current else {
            return true;
        };
        let newest = self.next.as_ref().unwrap_or(current);
        ticks < current.ticks() || self.keyframe_ticks(ticks) > newest.ticks()
    }

    fn seek(&mut self, ticks: i64) -> Result<()> {
        self.current = None;
        self.next = None;
        self.is_drained = false;
        self.decoder.reset();
        Ok(self.reader.seek(self.track, self.keyframe_ticks(ticks))?)
    }

    fn fill_next(&mut self) -> Result<()> {
        while self.next.is_none() {
            self.next = self.decoder.receive()?;
            if self.next.is_some() || self.is_drained {
                break;
            }
            if self.reader.read()?.is_some() {
                self.decoder.send(&self.reader)?;
            } else {
                self.decoder.finish()?;
                self.is_drained = true;
            }
        }
        Ok(())
    }
}
