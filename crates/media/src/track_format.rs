use std::ptr::NonNull;

use ffmpeg_sys_next as ff;

use crate::error::{MediaError, Result, check};
use crate::ffmpeg::CodecContext;
use crate::rotation::quarter_turns;
use crate::track_clock::TrackClock;

/// Describes an encoded track, so any number of files can be created for it.
pub struct TrackFormat {
    parameters: NonNull<ff::AVCodecParameters>,
    clock: TrackClock,
    name: Option<String>,
    /// Contains all other sounds of the file, for players that only play one.
    is_mix: bool,
}

// SAFETY: the parameters are never changed after creation.
unsafe impl Send for TrackFormat {}
unsafe impl Sync for TrackFormat {}

impl TrackFormat {
    pub(crate) fn new(codec: &CodecContext, name: Option<&str>) -> Result<Self> {
        let parameters = NonNull::new(unsafe { ff::avcodec_parameters_alloc() })
            .ok_or(MediaError::OutOfMemory("describe a track"))?;
        // SAFETY: the context is open, and encoders here count in 1/n seconds.
        let format = unsafe {
            Self {
                parameters,
                clock: TrackClock::new((*codec.as_ptr()).time_base.den as u32),
                name: name.map(str::to_owned),
                is_mix: false,
            }
        };
        let code =
            unsafe { ff::avcodec_parameters_from_context(parameters.as_ptr(), codec.as_ptr()) };
        check(code, "describe a track")?;
        Ok(format)
    }

    /// Describes a track of an existing file.
    ///
    /// # Safety
    /// `parameters` must be valid.
    pub(crate) unsafe fn from_parameters(
        parameters: *const ff::AVCodecParameters,
        time_base: ff::AVRational,
        name: Option<String>,
    ) -> Result<Self> {
        let copy = NonNull::new(unsafe { ff::avcodec_parameters_alloc() })
            .ok_or(MediaError::OutOfMemory("describe a track"))?;
        let format = Self {
            parameters: copy,
            clock: TrackClock::new((time_base.den / time_base.num.max(1)).max(1) as u32),
            name,
            is_mix: false,
        };
        check(
            unsafe { ff::avcodec_parameters_copy(copy.as_ptr(), parameters) },
            "describe a track",
        )?;
        Ok(format)
    }

    /// Marks the track that contains all other sounds, so that nobody plays them
    /// twice.
    pub fn as_mix(self) -> Self {
        let mut mix = self;
        mix.is_mix = true;
        mix
    }

    pub(crate) fn is_mix(&self) -> bool {
        self.is_mix
    }

    pub(crate) fn as_ptr(&self) -> *const ff::AVCodecParameters {
        self.parameters.as_ptr()
    }

    pub fn clock(&self) -> TrackClock {
        self.clock
    }

    /// Quarter turns to the right that bring its pictures upright.
    pub(crate) fn turns(&self) -> u8 {
        // SAFETY: the parameters live as long as this object.
        unsafe { quarter_turns(self.as_ptr()) }
    }

    pub fn ticks_per_second(&self) -> u32 {
        self.clock.ticks_per_second()
    }

    pub(crate) fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// Converts ticks of this track to microseconds.
    pub fn micros(&self, ticks: i64) -> i64 {
        self.clock.micros(ticks)
    }

    /// Converts microseconds to the nearest tick of this track.
    pub fn ticks(&self, micros: i64) -> i64 {
        self.clock.ticks(micros)
    }
}

impl Drop for TrackFormat {
    fn drop(&mut self) {
        let mut parameters = self.parameters.as_ptr();
        unsafe { ff::avcodec_parameters_free(&mut parameters) };
    }
}
