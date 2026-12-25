use std::path::Path;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use shadowcut_editor::{Footage, Player, PlayerEvent, read_peaks, read_thumbnails};

const SIZE: (u32, u32) = (960, 540);

/// Measures everything the editor does while a clip is open.
pub fn run(source: &Path, length: Duration) -> Result<()> {
    let start = Instant::now();
    let footage = Footage::read(&[source.to_owned()])?;
    let info = footage.info();
    println!("Description after {:.0?}", start.elapsed());

    let (send, events) = mpsc::channel();
    let edit = footage.unchanged();
    let player = Player::open(footage.clone(), edit, SIZE, move |event| {
        // The test may end before the player does.
        let _ = send.send((Instant::now(), event));
    });
    wait_for_picture(&events)?;
    println!("First picture after {:.0?}", start.elapsed());

    for part in [0.9, 0.35, 0.36, 0.1] {
        let time = (info.length as f64 * part) as i64;
        let start = Instant::now();
        player.seek(time);
        wait_for_picture(&events)?;
        println!("Seek to {part} after {:.0?}", start.elapsed());
    }

    player.seek(0);
    wait_for_picture(&events)?;
    let start = Instant::now();
    player.play();
    let (mut pictures, mut last, mut largest_error) = (0, None, 0.0_f64);
    while start.elapsed() < length {
        match events.recv_timeout(Duration::from_secs(1)) {
            Ok((_, PlayerEvent::Picture(_))) => pictures += 1,
            Ok((at, PlayerEvent::Position(position))) if position.time > 0 => {
                let ahead = position.time as f64 / 1e6 - (at - start).as_secs_f64();
                let first = *last.get_or_insert(ahead);
                largest_error = largest_error.max((ahead - first).abs());
            }
            Ok((_, PlayerEvent::Position(_))) => {}
            Ok((_, PlayerEvent::Ended)) => break,
            Ok((_, PlayerEvent::Failed(error))) => return Err(error.into()),
            Err(_) => bail!("the player stopped answering"),
        }
    }
    let seconds = start.elapsed().as_secs_f64();
    println!(
        "Played {seconds:.1} s with {:.0} pictures per second, clock within {:.0} ms, started {:.0} ms late",
        f64::from(pictures) / seconds,
        largest_error * 1000.0,
        -last.unwrap_or_default() * 1000.0
    );
    drop(player);

    let start = Instant::now();
    let times: Vec<i64> = (0..20).map(|index| info.length * index / 20).collect();
    let mut count = 0;
    read_thumbnails(&footage, &times, 48, |_, _| {
        count += 1;
        true
    })?;
    println!("{count} small pictures after {:.0?}", start.elapsed());

    let start = Instant::now();
    let peaks = read_peaks(&footage, |_| true)?;
    println!(
        "{} sounds examined after {:.0?}",
        peaks.len(),
        start.elapsed()
    );
    Ok(())
}

fn wait_for_picture(events: &mpsc::Receiver<(Instant, PlayerEvent)>) -> Result<()> {
    loop {
        match events.recv_timeout(Duration::from_secs(10)) {
            Ok((_, PlayerEvent::Picture(_))) => return Ok(()),
            Ok((_, PlayerEvent::Failed(error))) => return Err(error.into()),
            Ok(_) => {}
            Err(error) => return Err(error).context("there was no picture"),
        }
    }
}
