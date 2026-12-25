use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use shadowcut_audio::{AudioOutput, CHANNELS, SAMPLE_RATE};
use shadowcut_capture::GpuDevice;
use shadowcut_media::{Area, Look, Picture, PictureReader};

use crate::edit::ClipEdit;
use crate::error::{EditorError, Result};
use crate::footage::Footage;
use crate::playlist::Playlist;
use crate::sound_program::SoundProgram;
use crate::stretch::Stretch;
use crate::video_source::{VideoSource, graphics_card};
use shadowcut_audio::Mixer;

const STEREO: usize = CHANNELS as usize;
/// Showing more pictures than this per second only costs power.
const TICK: Duration = Duration::from_micros(16_600);
/// On the way to a distant picture, one of this many is shown. The graphics card
/// decodes them later than it is asked to, so a time limit would not help.
const APPROACH: usize = 8;
/// While one jump follows another, only scraps of sound would be heard.
const QUIET_AFTER_JUMP: Duration = Duration::from_millis(40);
/// Windows drops the first packets when a device starts.
const QUIET_AFTER_START: Duration = Duration::from_millis(30);
/// Sound that starts all at once crackles.
const FADE_IN: Duration = Duration::from_millis(12);

/// What the player reports from its own thread.
#[derive(Debug)]
pub enum PlayerEvent {
    /// The picture to show from now on.
    Picture(Picture),
    /// What is played now.
    Position(Position),
    /// The end was reached.
    Ended,
    /// Nothing can be shown anymore.
    Failed(EditorError),
}

#[derive(Clone, Copy, Debug)]
pub struct Position {
    /// The time of the timeline, in microseconds.
    pub time: i64,
    /// How often another time was chosen before. See [`Player::is_current`].
    jumps: u64,
}

/// Shows and plays the new clip. All work happens on its own thread,
/// so no call waits for it.
pub struct Player {
    /// Closing it ends the thread.
    commands: Option<Sender<Command>>,
    thread: Option<JoinHandle<()>>,
    jumps: AtomicU64,
}

enum Command {
    Play,
    Pause,
    /// The time, and the number of this jump.
    Seek(i64, u64),
    Edit(ClipEdit),
    Size((u32, u32)),
    Volume(f32),
    Speed(f32),
}

impl Player {
    /// Opens the footage and shows its first picture with the given size.
    pub fn open(
        footage: Footage,
        edit: ClipEdit,
        size: (u32, u32),
        on_event: impl Fn(PlayerEvent) + Send + 'static,
    ) -> Self {
        let (commands, receiver) = mpsc::channel();
        let thread = std::thread::spawn(move || {
            let result = Worker::open(&footage, edit, size)
                .and_then(|mut worker| worker.run(&receiver, &on_event));
            if let Err(error) = result {
                on_event(PlayerEvent::Failed(error));
            }
        });
        Self {
            commands: Some(commands),
            thread: Some(thread),
            jumps: AtomicU64::new(0),
        }
    }

    pub fn play(&self) {
        self.send(Command::Play);
    }

    pub fn pause(&self) {
        self.send(Command::Pause);
    }

    /// Goes to a time of the timeline.
    pub fn seek(&self, micros: i64) {
        let jump = self.jumps.fetch_add(1, Ordering::Relaxed) + 1;
        self.send(Command::Seek(micros, jump));
    }

    /// Whether a reported position is newer than the last call of
    /// [`seek`](Self::seek). Older ones would lead back for a moment.
    pub fn is_current(&self, position: Position) -> bool {
        position.jumps == self.jumps.load(Ordering::Relaxed)
    }

    /// Changes what is played, at once.
    pub fn set_edit(&self, edit: ClipEdit) {
        self.send(Command::Edit(edit));
    }

    /// Changes the size of the following pictures.
    pub fn set_size(&self, size: (u32, u32)) {
        self.send(Command::Size(size));
    }

    /// Makes everything louder or quieter. 1 is the volume of the edit.
    pub fn set_volume(&self, volume: f32) {
        self.send(Command::Volume(volume));
    }

    /// Plays faster or slower. 1 is the original speed.
    pub fn set_speed(&self, speed: f32) {
        self.send(Command::Speed(speed));
    }

    fn send(&self, command: Command) {
        if let Some(commands) = &self.commands {
            // After a failure, which was reported, there is no receiver.
            let _ = commands.send(command);
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.commands = None;
        if let Some(thread) = self.thread.take() {
            // A panic was already reported by the thread itself.
            let _ = thread.join();
        }
    }
}

struct Worker {
    gpu: Arc<GpuDevice>,
    video: VideoSource,
    pictures: PictureReader,
    sound: Arc<Mutex<Sound>>,
    /// The time of the timeline that is shown.
    position: i64,
    /// The number of the last jump.
    jumps: u64,
    playing: Option<Playing>,
    speed: f32,
    playlist: Playlist,
    /// The part of the picture that was sent, and how it looked.
    shown_part: (Area, Look),
    /// The time in the footage of the picture that was sent.
    shown_time: Option<i64>,
    /// The picture must be sent even if it is the same as before.
    must_redraw: bool,
}

/// What the sound output reads from its own thread.
struct Sound {
    program: SoundProgram,
    edit: ClipEdit,
    mixer: Mixer,
    mixed: Vec<f32>,
    /// Only for what is heard here.
    volume: f32,
    stretch: Stretch,
    /// Where the output continues when it starts again.
    beginning: Beginning,
    /// How many samples were written since then, for each side.
    written: usize,
}

#[derive(Clone, Copy)]
struct Beginning {
    /// The time of the timeline.
    time: i64,
    speed: f32,
    /// What is not heard at first.
    quiet: Duration,
}

struct Playing {
    /// The time of the timeline when it started.
    start: i64,
    clock: Clock,
}

/// Pictures follow the sound, because delays are easier to hear than to see.
enum Clock {
    Sound(AudioOutput),
    /// There is no sound, or no device to play it.
    Timer(Instant),
}

impl Worker {
    fn open(footage: &Footage, edit: ClipEdit, size: (u32, u32)) -> Result<Self> {
        let gpu = graphics_card()?;
        let video = VideoSource::open(&gpu, footage)?;
        Ok(Self {
            pictures: PictureReader::new(&gpu.device, &gpu.context, size)?,
            gpu,
            video,
            position: 0,
            playlist: Playlist::new(&edit),
            shown_part: (Area::WHOLE, Look::default()),
            shown_time: None,
            jumps: 0,
            sound: Arc::new(Mutex::new(Sound {
                program: SoundProgram::new(footage)?,
                edit,
                mixer: Mixer::new(),
                mixed: Vec::new(),
                volume: 1.0,
                stretch: Stretch::new(1.0),
                beginning: Beginning {
                    time: 0,
                    speed: 1.0,
                    quiet: Duration::ZERO,
                },
                written: 0,
            })),
            playing: None,
            speed: 1.0,
            must_redraw: true,
        })
    }

    /// Works until the player is dropped.
    fn run(&mut self, commands: &Receiver<Command>, send: &impl Fn(PlayerEvent)) -> Result<()> {
        loop {
            let started = Instant::now();
            self.follow_clock(send);
            let has_arrived = self.show(send)?;
            let command = if self.playing.is_some() || !has_arrived {
                if has_arrived {
                    // Waiting for a command with a time limit is much less precise.
                    std::thread::sleep(TICK.saturating_sub(started.elapsed()));
                }
                match commands.try_recv() {
                    Err(TryRecvError::Empty) => continue,
                    received => received.ok(),
                }
            } else {
                commands.recv().ok()
            };
            let Some(command) = command else {
                return Ok(());
            };
            self.apply(command)?;
            // While the mouse moves, only the latest position matters.
            for command in commands.try_iter() {
                self.apply(command)?;
            }
        }
    }

    /// Sends the current picture if it looks different from the last one. If it
    /// takes a while to reach, others on the way are sent as well, and `false`
    /// is returned until it is there.
    fn show(&mut self, send: &impl Fn(PlayerEvent)) -> Result<bool> {
        let Some((part, source)) = self.playlist.at(self.position) else {
            return Ok(true);
        };
        let wanted = part.shown_at(source);
        let has_arrived = self.video.approach(source, APPROACH)?;
        let time = self.video.current_time();
        let is_wanted = if has_arrived {
            time != self.shown_time || self.must_redraw || wanted != self.shown_part
        } else {
            is_nearer(time, self.shown_time, source)
        };
        if is_wanted {
            self.must_redraw = false;
            self.shown_part = wanted;
            self.shown_time = time;
            if let Some(frame) = self.video.current() {
                let (area, look) = wanted;
                let whole = look.fitting(frame.size(), self.pictures.size());
                let picture = self.pictures.read(frame, whole.part(area), look)?;
                send(PlayerEvent::Picture(picture));
            }
        }
        Ok(has_arrived)
    }

    fn apply(&mut self, command: Command) -> Result<()> {
        match command {
            Command::Play => self.play(),
            Command::Pause => self.playing = None,
            Command::Seek(position, jump) => {
                self.position = position;
                self.jumps = jump;
                self.play_on();
            }
            // Playing goes on, because the sound follows the edit by itself.
            Command::Edit(edit) => {
                self.playlist = Playlist::new(&edit);
                lock(&self.sound).edit = edit;
            }
            Command::Size(size) => {
                self.pictures = PictureReader::new(&self.gpu.device, &self.gpu.context, size)?;
                self.must_redraw = true;
            }
            Command::Volume(volume) => lock(&self.sound).volume = volume,
            Command::Speed(speed) => {
                self.speed = speed;
                self.play_on();
            }
        }
        Ok(())
    }

    fn play(&mut self) {
        // Two outputs would read the same sounds at once.
        self.playing = None;
        let start = self.choose_beginning(QUIET_AFTER_START);
        let has_sound = !lock(&self.sound).edit.tracks.is_empty();

        let output = has_sound.then(|| {
            let sound = Arc::clone(&self.sound);
            AudioOutput::start(move |samples, is_new| lock(&sound).fill(samples, is_new))
        });
        self.playing = Some(Playing {
            start,
            clock: match output {
                Some(Ok(output)) => Clock::Sound(output),
                _ => Clock::Timer(Instant::now()),
            },
        });
    }

    /// Continues at the current position if it is playing.
    fn play_on(&mut self) {
        match self.playing.take() {
            Some(Playing {
                clock: Clock::Sound(output),
                ..
            }) if output.is_running() => {
                let start = self.choose_beginning(QUIET_AFTER_JUMP);
                output.restart();
                self.playing = Some(Playing {
                    start,
                    clock: Clock::Sound(output),
                });
            }
            Some(_) => self.play(),
            None => {}
        }
    }

    /// Tells the sound where to continue. At the end, that is the start.
    fn choose_beginning(&mut self, quiet: Duration) -> i64 {
        if self.position >= self.playlist.length() {
            self.position = 0;
        }
        lock(&self.sound).beginning = Beginning {
            time: self.position,
            speed: self.speed,
            quiet,
        };
        self.position
    }

    fn follow_clock(&mut self, send: &impl Fn(PlayerEvent)) {
        let Some(playing) = &self.playing else {
            return;
        };
        let played = match &playing.clock {
            // Another device may have taken over.
            Clock::Sound(output) if !output.is_running() => return self.play(),
            Clock::Sound(output) => output.played(),
            Clock::Timer(start) => start.elapsed(),
        };
        let time = playing.start + played.mul_f32(self.speed).as_micros() as i64;
        let has_ended = time >= self.playlist.length();
        self.position = time.min(self.playlist.length());
        send(PlayerEvent::Position(Position {
            time: self.position,
            jumps: self.jumps,
        }));
        if has_ended {
            self.playing = None;
            send(PlayerEvent::Ended);
        }
    }
}

/// Whether a picture is closer to the wanted one than what is shown. Otherwise
/// going a little back would first lead far back.
fn is_nearer(time: Option<i64>, shown: Option<i64>, wanted: i64) -> bool {
    let distance = |time: i64| time.abs_diff(wanted);
    match (time, shown) {
        (Some(time), Some(shown)) => distance(time) < distance(shown),
        (time, None) => time.is_some(),
        (None, _) => false,
    }
}

/// Makes the first samples silent and the next ones louder and louder.
/// `written` is how many there were before, for each side.
fn fade_in(samples: &mut [f32], written: usize, quiet: Duration) {
    let count = |time: Duration| time.as_secs_f32() * SAMPLE_RATE as f32;
    let (quiet, rise) = (count(quiet), count(FADE_IN));
    if written as f32 >= quiet + rise {
        return;
    }
    for (index, frame) in samples.chunks_mut(STEREO).enumerate() {
        let loudness = ((written + index) as f32 - quiet) / rise;
        frame
            .iter_mut()
            .for_each(|sample| *sample *= loudness.clamp(0.0, 1.0));
    }
}

impl Sound {
    /// Writes what is heard next, or first after a new start.
    fn fill(&mut self, samples: &mut [f32], is_new: bool) {
        if is_new {
            self.program.restart(self.beginning.time);
            self.mixer = Mixer::new();
            self.stretch = Stretch::new(self.beginning.speed);
            self.written = 0;
        }
        self.produce(samples);
        fade_in(samples, self.written, self.beginning.quiet);
        self.written += samples.len() / STEREO;
    }

    fn produce(&mut self, samples: &mut [f32]) {
        if self.stretch.is_neutral() {
            return self.read(samples);
        }
        let mut stretch = std::mem::replace(&mut self.stretch, Stretch::new(1.0));
        stretch.fill(samples, |original| self.read(original));
        self.stretch = stretch;
    }

    /// Writes the next samples of the result, and silence after its end.
    fn read(&mut self, samples: &mut [f32]) {
        let mut filled = 0;
        while filled < samples.len() {
            let most = (samples.len() - filled) / STEREO;
            // A damaged file also stops the pictures, which reports the reason.
            let Ok(tracks) = self.program.read(&self.edit, most) else {
                break;
            };
            self.mixer.mix(tracks, &mut self.mixed);
            if tracks.iter().all(Vec::is_empty) {
                break;
            }
            for (sample, mixed) in samples[filled..].iter_mut().zip(&self.mixed) {
                *sample = mixed * self.volume;
            }
            filled += self.mixed.len();
        }
        samples[filled..].fill(0.0);
    }
}

fn lock(sound: &Mutex<Sound>) -> MutexGuard<'_, Sound> {
    sound.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sound_starts_softly_across_blocks() {
        let mut all = Vec::new();
        for block in [100, 700, 480, 2000, 960] {
            let mut samples = vec![1.0; block * STEREO];
            fade_in(&mut samples, all.len() / STEREO, QUIET_AFTER_JUMP);
            all.extend(samples);
        }
        let quiet = (0.040 * SAMPLE_RATE as f32) as usize * STEREO;
        assert!(all[..quiet].iter().all(|&sample| sample == 0.0));
        assert_eq!(all.last(), Some(&1.0));
        // No step is large enough to be heard as a click.
        assert!(all.windows(2).all(|pair| (pair[1] - pair[0]).abs() < 0.01));
    }

    #[test]
    fn pictures_on_the_way_only_come_closer() {
        assert!(is_nearer(Some(5), None, 90));
        assert!(is_nearer(Some(80), Some(10), 90));
        // Slightly back from 95 to 90: the picture at 60 stays hidden.
        assert!(!is_nearer(Some(60), Some(95), 90));
        assert!(!is_nearer(None, Some(95), 90));
    }
}
