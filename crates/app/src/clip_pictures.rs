//! Previews of clips and covers of games, loaded in the background.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use shadowcut_editor::{Footage, read_thumbnails};
use shadowcut_platform::ComGuard;
use slint::{Image, Rgb8Pixel, SharedPixelBuffer};

use crate::app::in_window;
use crate::clip_files::ClipFile;
use crate::clips_page;
use crate::shell;

/// As wide as a card on the page of the clips.
const PREVIEW_SIZE: i32 = 320;
/// Fills the record page.
const LARGE_SIZE: i32 = 1280;
const COVER_SIZE: i32 = 600;
const ICON_SIZE: i32 = 64;
/// Previews need about 40 MB then.
const MOST_PREVIEWS: usize = 240;

pub enum Wanted {
    Clip(ClipFile),
    /// The same clip in a large picture. Only the last one is kept.
    Large(ClipFile),
    Cover(PathBuf),
    Icon(PathBuf),
}

struct ClipInfo {
    modified: SystemTime,
    duration: Option<Duration>,
    preview: Option<Image>,
}

struct LargePicture {
    path: PathBuf,
    modified: SystemTime,
    picture: Option<Image>,
}

impl LargePicture {
    fn shows(&self, clip: &ClipFile) -> bool {
        self.path == clip.path && self.modified == clip.modified
    }
}

/// Everything that was loaded so far.
#[derive(Default)]
pub struct ClipPictures {
    clips: RefCell<HashMap<PathBuf, ClipInfo>>,
    large: RefCell<Option<LargePicture>>,
    covers: RefCell<HashMap<PathBuf, Option<Image>>>,
    icons: RefCell<HashMap<PathBuf, Option<Image>>>,
    /// Counts the requests, so an older one stops.
    request: Arc<AtomicU64>,
}

impl ClipPictures {
    pub fn preview(&self, clip: &Path) -> Image {
        let clips = self.clips.borrow();
        let preview = clips.get(clip).and_then(|info| info.preview.clone());
        preview.unwrap_or_default()
    }

    pub fn duration(&self, clip: &Path) -> Option<Duration> {
        self.clips.borrow().get(clip)?.duration
    }

    /// `None` until it is loaded, or if another clip was loaded last.
    pub fn large(&self, clip: &ClipFile) -> Option<Image> {
        let large = self.large.borrow();
        let large = large.as_ref().filter(|large| large.shows(clip));
        large.and_then(|large| large.picture.clone())
    }

    /// `None` until it is loaded, or if it is damaged.
    pub fn cover(&self, path: &Path) -> Option<Image> {
        self.covers.borrow().get(path).cloned().flatten()
    }

    /// `None` until it is loaded, or if there is none.
    pub fn icon(&self, path: &Path) -> Option<Image> {
        self.icons.borrow().get(path).cloned().flatten()
    }

    pub fn forget_covers(&self) {
        self.covers.borrow_mut().clear();
    }

    /// Keeps what is known of a clip that got another place.
    pub fn moved(&self, from: &Path, to: &Path) {
        let mut clips = self.clips.borrow_mut();
        if let Some(info) = clips.remove(from) {
            clips.insert(to.to_owned(), info);
        }
    }

    /// Forgets clips that changed or are gone, and tries again to get previews
    /// that Windows did not have yet.
    pub fn keep_only(&self, files: &[ClipFile]) {
        let files = files.iter();
        let known: HashMap<_, _> = files.map(|file| (&file.path, file.modified)).collect();
        self.clips
            .borrow_mut()
            .retain(|path, info| info.preview.is_some() && known.get(path) == Some(&info.modified));
    }

    /// Forgets the clips that are not wanted if there are too many, and returns
    /// them.
    pub fn make_room(&self, wanted: &[Wanted]) -> Vec<PathBuf> {
        let mut clips = self.clips.borrow_mut();
        if clips.len() <= MOST_PREVIEWS {
            return Vec::new();
        }
        let wanted = wanted.iter().filter_map(|wanted| match wanted {
            Wanted::Clip(file) => Some(&file.path),
            _ => None,
        });
        let wanted: HashSet<_> = wanted.collect();
        let gone = clips.extract_if(|path, _| !wanted.contains(path));
        gone.map(|(path, _)| path).collect()
    }

    /// Loads what is missing, in this order, instead of what was wanted before.
    pub fn load(&self, mut wanted: Vec<Wanted>) {
        let latest = Arc::clone(&self.request);
        let request = latest.fetch_add(1, Ordering::Relaxed) + 1;
        let (clips, covers) = (self.clips.borrow(), self.covers.borrow());
        let (icons, large) = (self.icons.borrow(), self.large.borrow());
        wanted.retain(|wanted| match wanted {
            Wanted::Clip(file) => !clips.contains_key(&file.path),
            Wanted::Large(file) => !large.as_ref().is_some_and(|large| large.shows(file)),
            Wanted::Cover(path) => !covers.contains_key(path),
            Wanted::Icon(path) => !icons.contains_key(path),
        });
        if wanted.is_empty() {
            return;
        }
        std::thread::spawn(move || {
            let _com = ComGuard::for_shell();
            for wanted in wanted {
                if latest.load(Ordering::Relaxed) != request {
                    return;
                }
                load_one(wanted);
            }
        });
    }
}

/// A picture of a clip that is about this wide.
fn picture(clip: &Path, size: i32) -> Option<SharedPixelBuffer<Rgb8Pixel>> {
    shell::picture(clip, size).or_else(|| first_picture(clip, size as u32 * 9 / 16))
}

/// The first picture of a clip that Windows cannot decode, such as HEVC without
/// the extension from its store.
fn first_picture(clip: &Path, height: u32) -> Option<SharedPixelBuffer<Rgb8Pixel>> {
    let footage = Footage::read(&[clip.to_owned()]).ok()?;
    let mut first = None;
    // A clip without a readable picture just shows none.
    let _ = read_thumbnails(&footage, &[0], height, |_, picture| {
        first = Some(SharedPixelBuffer::clone_from_slice(
            picture.pixels.as_flattened(),
            picture.width,
            picture.height,
        ));
        false
    });
    first
}

fn load_one(wanted: Wanted) {
    match wanted {
        Wanted::Clip(file) => {
            let duration = shell::duration(&file.path);
            let preview = picture(&file.path, PREVIEW_SIZE);
            in_window(move |app| {
                let info = ClipInfo {
                    modified: file.modified,
                    duration,
                    preview: preview.map(Image::from_rgb8),
                };
                let clips = &app.clips.pictures().clips;
                clips.borrow_mut().insert(file.path.clone(), info);
                clips_page::picture_loaded(app, &file.path);
            });
        }
        Wanted::Large(file) => {
            let picture = picture(&file.path, LARGE_SIZE);
            in_window(move |app| {
                app.clips.pictures().large.replace(Some(LargePicture {
                    path: file.path,
                    modified: file.modified,
                    picture: picture.map(Image::from_rgb8),
                }));
                clips_page::show_large_picture(app);
            });
        }
        Wanted::Cover(path) => {
            let cover = shell::picture(&path, COVER_SIZE);
            in_window(move |app| {
                let covers = &app.clips.pictures().covers;
                let cover = cover.map(Image::from_rgb8);
                covers.borrow_mut().insert(path.clone(), cover);
                clips_page::picture_loaded(app, &path);
            });
        }
        Wanted::Icon(path) => {
            let icon = shell::clear_icon(&path, ICON_SIZE);
            in_window(move |app| {
                let icons = &app.clips.pictures().icons;
                let icon = icon.map(Image::from_rgba8_premultiplied);
                icons.borrow_mut().insert(path.clone(), icon);
                clips_page::picture_loaded(app, &path);
            });
        }
    }
}
