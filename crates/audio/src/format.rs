use windows::Win32::Media::Audio::WAVEFORMATEX;

pub const SAMPLE_RATE: u32 = 48_000;
pub const CHANNELS: u16 = 2;

const IEEE_FLOAT: u16 = 3;

/// The format used throughout the app: 48 kHz stereo, 32-bit float.
pub fn wave_format() -> WAVEFORMATEX {
    let block_align = CHANNELS * size_of::<f32>() as u16;
    WAVEFORMATEX {
        wFormatTag: IEEE_FLOAT,
        nChannels: CHANNELS,
        nSamplesPerSec: SAMPLE_RATE,
        nAvgBytesPerSec: SAMPLE_RATE * u32::from(block_align),
        nBlockAlign: block_align,
        wBitsPerSample: 8 * size_of::<f32>() as u16,
        cbSize: 0,
    }
}
