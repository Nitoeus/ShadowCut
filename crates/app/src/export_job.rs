//! Writes a new clip in the background.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use shadowcut_editor::{
    ClipEdit, EditorError, ExportOptions, Footage, SoundFileOptions, can_fit, export, export_sounds,
};
use shadowcut_i18n::Texts;
use slint::{ModelRc, VecModel};

const PROGRESS_INTERVAL: Duration = Duration::from_millis(50);
/// The sizes to choose from, in the order of the window. Chat programs count a
/// megabyte as at least this many bytes.
const SIZES: [Option<u64>; 4] = [None, Some(10_000_000), Some(25_000_000), Some(50_000_000)];

/// A running export, which stops when this is dropped.
pub struct ExportJob {
    is_cancelled: Arc<AtomicBool>,
}

impl Drop for ExportJob {
    fn drop(&mut self) {
        self.is_cancelled.store(true, Ordering::Relaxed);
    }
}

/// Both reports arrive on another thread.
pub fn start(
    footage: Footage,
    edit: ClipEdit,
    options: ExportOptions,
    target: PathBuf,
    on_progress: impl Fn(f32) + Send + 'static,
    on_end: impl FnOnce(Result<(), EditorError>, PathBuf, ClipEdit) + Send + 'static,
) -> ExportJob {
    run(on_progress, move |progress| {
        let result = export(&footage, &edit, &options, &target, progress);
        on_end(result, target, edit);
    })
}

/// Like [`start`], for a whole clip that only gets smaller.
pub fn start_smaller(
    clip: PathBuf,
    options: ExportOptions,
    target: PathBuf,
    on_progress: impl Fn(f32) + Send + 'static,
    on_end: impl FnOnce(Result<(), EditorError>, PathBuf) + Send + 'static,
) -> ExportJob {
    run(on_progress, move |progress| {
        let result = Footage::read(std::slice::from_ref(&clip)).and_then(|footage| {
            export(&footage, &footage.unchanged(), &options, &target, progress)
        });
        on_end(result, target);
    })
}

/// Like [`start`], for files that only have sound. Reports all of them.
pub fn start_sounds(
    footage: Footage,
    edit: ClipEdit,
    options: SoundFileOptions,
    target: PathBuf,
    on_progress: impl Fn(f32) + Send + 'static,
    on_end: impl FnOnce(Result<Vec<PathBuf>, EditorError>) + Send + 'static,
) -> ExportJob {
    run(on_progress, move |progress| {
        on_end(export_sounds(&footage, &edit, options, &target, progress));
    })
}

/// `work` calls what it receives with its progress, and learns whether to go on.
fn run(
    on_progress: impl Fn(f32) + Send + 'static,
    work: impl FnOnce(&mut dyn FnMut(f32) -> bool) + Send + 'static,
) -> ExportJob {
    let is_cancelled = Arc::new(AtomicBool::new(false));
    let job = ExportJob {
        is_cancelled: Arc::clone(&is_cancelled),
    };
    std::thread::spawn(move || {
        let mut last_shown = Instant::now();
        work(&mut |progress| {
            if last_shown.elapsed() >= PROGRESS_INTERVAL {
                last_shown = Instant::now();
                on_progress(progress);
            }
            !is_cancelled.load(Ordering::Relaxed)
        });
    });
    job
}

/// Why a file could not be written, for the user.
pub fn reason(error: &EditorError, texts: &Texts) -> String {
    match error {
        EditorError::Silent => texts.get("export.silent"),
        EditorError::TooLong => texts.get("export.too_long"),
        // Most of the others come from Windows, in its own language.
        error => error.to_string(),
    }
}

/// The largest size of the file in bytes, for a choice of the window.
pub fn largest(choice: i32) -> Option<u64> {
    SIZES.get(choice as usize).copied().flatten()
}

/// Which of the sizes are possible for a length in microseconds.
pub fn possible(length: i64) -> ModelRc<bool> {
    let possible = SIZES.map(|size| size.is_none_or(|size| can_fit(length, size)));
    ModelRc::from(Rc::new(VecModel::from(possible.to_vec())))
}

#[cfg(test)]
mod tests {
    use shadowcut_i18n::Language;

    use super::*;

    #[test]
    fn known_reasons_are_told_in_the_language_of_the_window() {
        let texts = Texts::new(Language::Turkish);
        for (error, key) in [
            (EditorError::Silent, "export.silent"),
            (EditorError::TooLong, "export.too_long"),
        ] {
            assert_eq!(reason(&error, &texts), texts.get(key));
            assert_ne!(reason(&error, &texts), error.to_string());
        }
    }
}
