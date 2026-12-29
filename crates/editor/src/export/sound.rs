use shadowcut_audio::{CHANNELS, SAMPLE_RATE};
use shadowcut_media::{AudioEncoder, AudioFormat, Mp4Writer, TrackFormat};

use super::budget::Budget;
use super::{ExportOptions, SoundLayout, VIDEO_TRACK};
use crate::edit::ClipEdit;
use crate::error::Result;
use crate::footage::Footage;
use crate::sound_program::SoundProgram;
use crate::sound_source::frame_at;
use shadowcut_audio::Mixer;

/// The sounds that can be heard in the new clip, in the order of the user.
pub(super) fn heard_sounds(footage: &Footage, edit: &ClipEdit) -> Vec<usize> {
    let (known, length) = (footage.info().sounds.len(), edit.length());
    let is_heard = |sound: usize| {
        let track = edit.tracks.get(sound);
        track.is_some_and(|track| track.is_heard(length))
    };
    let sounds = edit.order.iter().copied();
    sounds
        .filter(|&sound| sound < known && is_heard(sound))
        .collect()
}

/// How many tracks a file has in which this many sounds can be heard.
pub(super) fn track_count(heard: usize, layout: SoundLayout) -> usize {
    match layout {
        SoundLayout::Mixed => heard.min(1),
        SoundLayout::Separate if heard > 1 => heard + 1,
        SoundLayout::Separate => heard,
    }
}

/// Frames that are produced at once.
pub(super) const BLOCK: i64 = 4800;

/// Writes the sounds that remain.
pub(super) struct SoundExport {
    program: SoundProgram,
    edit: ClipEdit,
    outputs: Vec<Output>,
    mixer: Mixer,
    mixed: Vec<f32>,
}

/// One track of the new file.
struct Output {
    /// The sound it contains, or all of them.
    sound: Option<usize>,
    name: String,
    encoder: AudioEncoder,
}

impl SoundExport {
    pub fn open(
        footage: &Footage,
        edit: &ClipEdit,
        options: &ExportOptions,
        budget: Option<Budget>,
    ) -> Result<Self> {
        let names = &footage.info().sounds;
        let heard = heard_sounds(footage, edit);

        let tracks: Vec<_> = match options.sounds {
            SoundLayout::Mixed if heard.is_empty() => Vec::new(),
            SoundLayout::Mixed => vec![(None, options.mixed_name.clone())],
            SoundLayout::Separate => {
                // Most players only play the first track, so it has everything.
                let mix = (heard.len() > 1).then(|| (None, options.mixed_name.clone()));
                let single = heard
                    .iter()
                    .map(|&sound| (Some(sound), names[sound].clone().unwrap_or_default()));
                mix.into_iter().chain(single).collect()
            }
        };
        let bitrate = budget.map_or(options.sound_bitrate, |budget| {
            budget.sound / tracks.len().max(1) as u64
        });
        Ok(Self {
            program: SoundProgram::new(footage)?,
            edit: edit.clone(),
            outputs: tracks
                .into_iter()
                .map(|(sound, name)| Output::new(sound, name, bitrate))
                .collect::<Result<_>>()?,
            mixer: Mixer::new(),
            mixed: Vec::new(),
        })
    }

    pub fn formats(&self) -> Result<Vec<TrackFormat>> {
        let has_others = self.outputs.len() > 1;
        self.outputs
            .iter()
            .map(|output| {
                let format = output.encoder.format(&output.name)?;
                let is_mix = output.sound.is_none() && has_others;
                Ok(if is_mix { format.as_mix() } else { format })
            })
            .collect()
    }

    /// Writes all sounds before a time in the result.
    pub fn write_until(&mut self, time: i64, writer: &mut Mp4Writer) -> Result<()> {
        let end = frame_at(time);
        while !self.outputs.is_empty() && self.program.position() < end {
            let most = (end - self.program.position()).min(BLOCK) as usize;
            let tracks = self.program.read(&self.edit, most)?;
            if tracks.iter().all(Vec::is_empty) {
                break;
            }
            self.mixer.mix(tracks, &mut self.mixed);
            for (index, output) in self.outputs.iter_mut().enumerate() {
                let samples = match output.sound {
                    Some(sound) => &tracks[sound],
                    None => &self.mixed,
                };
                output.write(index, writer, |encoder, write| {
                    encoder.encode(samples, write)
                })?;
            }
        }
        Ok(())
    }

    pub fn finish(&mut self, writer: &mut Mp4Writer) -> Result<()> {
        for (index, output) in self.outputs.iter_mut().enumerate() {
            output.write(index, writer, |encoder, write| encoder.finish(write))?;
        }
        Ok(())
    }
}

impl Output {
    fn new(sound: Option<usize>, name: String, bitrate: u64) -> Result<Self> {
        Ok(Self {
            sound,
            name,
            encoder: AudioEncoder::new(&AudioFormat {
                sample_rate: SAMPLE_RATE,
                channels: CHANNELS,
                bitrate,
            })?,
        })
    }

    fn write(
        &mut self,
        index: usize,
        writer: &mut Mp4Writer,
        encode: impl FnOnce(
            &mut AudioEncoder,
            &mut dyn FnMut(&shadowcut_media::EncodedPacket<'_>),
        ) -> shadowcut_media::Result<()>,
    ) -> Result<()> {
        let mut written = Ok(());
        encode(&mut self.encoder, &mut |packet| {
            // The encoder starts with a packet that only prepares the decoder.
            if packet.pts >= 0 && written.is_ok() {
                written = writer.write(VIDEO_TRACK + 1 + index, packet);
            }
        })?;
        Ok(written?)
    }
}
