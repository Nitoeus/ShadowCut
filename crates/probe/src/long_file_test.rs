use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::Result;
use shadowcut_capture::{Display, GpuDevice};
use shadowcut_media::{
    AudioEncoder, AudioFormat, EncodedPacket, GpuFramePool, Mp4Writer, VideoCodec, VideoEncoder,
    VideoSettings,
};

use crate::usage::UsageMeter;

const FPS: u32 = 120;
const FRAMES_PER_KEYFRAME: u64 = 2 * FPS as u64;
const FRAME_BYTES: usize = 8_000;
const AUDIO_TRACKS: usize = 4;
const SAMPLE_RATE: u32 = 48_000;
const SAMPLES_PER_PACKET: u64 = 1024;
const AUDIO_BYTES: usize = 500;
const REPORTS: u64 = 6;

/// Writes a recording of this length as fast as the disk allows, to see how
/// much memory a long one needs.
pub fn run(display: &Display, path: &Path, length: Duration) -> Result<()> {
    let gpu = GpuDevice::for_display(display)?;
    let settings = VideoSettings {
        codec: VideoCodec::H264,
        width: 1280,
        height: 720,
        fps: FPS,
        bitrate: 8_000_000,
    };
    let pool = GpuFramePool::new(&gpu.device, settings.width, settings.height)?;
    let mut tracks = vec![VideoEncoder::new(&settings, &pool)?.format()?];
    for track in 1..=AUDIO_TRACKS {
        let encoder = AudioEncoder::new(&AudioFormat {
            sample_rate: SAMPLE_RATE,
            channels: 2,
            bitrate: 192_000,
        })?;
        tracks.push(encoder.format(&format!("Track {track}"))?);
    }
    let mut writer = Mp4Writer::create(path, &tracks)?;
    drop((pool, gpu));

    // A NAL unit of a picture, as the encoder would deliver it.
    let mut picture = vec![0x55; FRAME_BYTES];
    picture[..5].copy_from_slice(&[0, 0, 0, 1, 0x41]);
    let sound = vec![0x21; AUDIO_BYTES];

    let meter = UsageMeter::start()?;
    let frames = length.as_secs() * u64::from(FPS);
    let mut audio_packets = 0;
    for frame in 0..frames {
        let keyframe = frame % FRAMES_PER_KEYFRAME == 0;
        picture[4] = if keyframe { 0x65 } else { 0x41 };
        writer.write(0, &packet(&picture, frame, 1, keyframe))?;
        while audio_packets * SAMPLES_PER_PACKET * u64::from(FPS) < frame * u64::from(SAMPLE_RATE) {
            let time = audio_packets * SAMPLES_PER_PACKET;
            for track in 1..=AUDIO_TRACKS {
                writer.write(track, &packet(&sound, time, SAMPLES_PER_PACKET, true))?;
            }
            audio_packets += 1;
        }
        if (frame + 1) % (frames / REPORTS) == 0 {
            println!(
                "{:3} min recorded: {:.1} MB",
                (frame + 1) / u64::from(FPS) / 60,
                meter.read()?.private_mb
            );
        }
    }
    let started = Instant::now();
    writer.finish()?;
    println!(
        "Completed in {} ms, {:.1} MB",
        started.elapsed().as_millis(),
        meter.read()?.private_mb
    );
    Ok(())
}

fn packet(data: &[u8], time: u64, duration: u64, keyframe: bool) -> EncodedPacket<'_> {
    EncodedPacket {
        data,
        pts: time as i64,
        dts: time as i64,
        duration: duration as i64,
        keyframe,
    }
}
