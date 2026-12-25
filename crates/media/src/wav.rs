use std::fs::File;
use std::io::{BufWriter, Error, ErrorKind, Result, Seek, SeekFrom, Write};
use std::path::Path;

const HEADER: u32 = 44;
const BYTES_PER_SAMPLE: u16 = 2;

/// Writes a WAV file with 16 bits per sample.
pub(crate) struct WavWriter {
    file: BufWriter<File>,
    channels: u16,
    sample_rate: u32,
    /// Bytes of sound so far.
    size: u32,
}

impl WavWriter {
    pub fn create(path: &Path, sample_rate: u32, channels: u16) -> Result<Self> {
        let mut writer = Self {
            file: BufWriter::new(File::create(path)?),
            channels,
            sample_rate,
            size: 0,
        };
        // The sizes are only known at the end.
        writer.write_header()?;
        Ok(writer)
    }

    /// Adds interleaved samples.
    pub fn write(&mut self, samples: &[f32]) -> Result<()> {
        let added = samples.len() as u64 * u64::from(BYTES_PER_SAMPLE);
        let size = u64::from(self.size) + added;
        // The format has no room for larger numbers.
        self.size = u32::try_from(size)
            .ok()
            .filter(|size| *size <= u32::MAX - HEADER)
            .ok_or_else(|| Error::new(ErrorKind::FileTooLarge, "a WAV file ends at 4 GB"))?;
        for sample in samples {
            let sample = (sample * f32::from(i16::MAX)).round() as i16;
            self.file.write_all(&sample.to_le_bytes())?;
        }
        Ok(())
    }

    pub fn finish(mut self) -> Result<()> {
        self.file.seek(SeekFrom::Start(0))?;
        self.write_header()?;
        self.file.flush()
    }

    fn write_header(&mut self) -> Result<()> {
        let frame = self.channels * BYTES_PER_SAMPLE;
        let mut header = Vec::with_capacity(HEADER as usize);
        header.extend(b"RIFF");
        header.extend((HEADER - 8 + self.size).to_le_bytes());
        header.extend(b"WAVEfmt ");
        header.extend(16_u32.to_le_bytes());
        header.extend(1_u16.to_le_bytes());
        header.extend(self.channels.to_le_bytes());
        header.extend(self.sample_rate.to_le_bytes());
        header.extend((self.sample_rate * u32::from(frame)).to_le_bytes());
        header.extend(frame.to_le_bytes());
        header.extend((BYTES_PER_SAMPLE * 8).to_le_bytes());
        header.extend(b"data");
        header.extend(self.size.to_le_bytes());
        self.file.write_all(&header)
    }
}
