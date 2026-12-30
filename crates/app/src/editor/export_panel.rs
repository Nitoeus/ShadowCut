//! What the user chooses for a new file, and how large that would be.

use shadowcut_editor::{
    Estimate, Estimator, ExportOptions, SoundFileOptions, SoundLayout, VideoCodec, can_copy,
    can_fit,
};
use slint::ComponentHandle;

use super::session::Session;
use super::view::exact_clock;
use super::{in_session, with_session};
use crate::app::App;
use crate::export_choices::{self, HEIGHTS, RATES, useless};
use crate::export_job;
use crate::export_queue::{self, Task, Work};
use crate::ui::{EditorState, ExportState};

pub fn connect(app: &App) {
    let state = app.ui.global::<ExportState>();
    state.on_open_options(|| with_session(open_options));
    state.on_update_size(super::show_export_size);
    state.on_start(|| with_session(start));
}

/// Those that lower the resolution and the pictures per second.
const SHRINKING_PRESETS: [i32; 2] = [1, 2];

/// Hides the choices.
pub fn reset(app: &App) {
    app.ui.global::<ExportState>().set_options_visible(false);
}

/// Reads on another thread what the size of the new file depends on.
pub fn read_footage(app: &App, session: &mut Session) {
    session.estimator = None;
    show_size(app, session);
    let (id, footage) = (session.id(), session.footage().clone());
    std::thread::spawn(move || {
        // Exporting reads the same files and reports what is wrong with them.
        let estimator = Estimator::read(&footage).ok();
        in_session(id, move |app, session| {
            if *session.footage() == footage {
                session.estimator = estimator;
                edit_changed(app, session);
            }
        });
    });
}

/// Follows the edit, once the footage is known.
pub fn edit_changed(app: &App, session: &mut Session) {
    if session.estimator.is_some() {
        prepare(app, session);
        show_size(app, session);
    }
}

fn open_options(app: &App, session: &mut Session) {
    session.stop(app);
    prepare(app, session);
    show_size(app, session);
    app.ui.global::<ExportState>().set_options_visible(true);
}

/// Tells the window what is possible with this clip.
fn prepare(app: &App, session: &mut Session) {
    if session.estimator.is_none() {
        session.estimator = Estimator::read(session.footage()).ok();
    }
    let info = session.footage().info();
    let state = app.ui.global::<ExportState>();
    state.set_new_length(exact_clock(session.edit().length(), 1).into());
    let estimator = session.estimator.as_ref();
    state.set_can_copy(match estimator {
        Some(estimator) => estimator.can_copy(session.edit()),
        None => can_copy(session.edit()),
    });
    state.set_possible_sizes(export_job::possible(session.edit().length()));
    state.set_useless_heights(useless(&HEIGHTS, info.size.1));
    state.set_useless_rates(useless(&RATES, info.fps));
    let codec = estimator.and_then(Estimator::codec);
    state.set_source_codec(export_choices::codec_choice(codec));
    let bitrate = estimator.map_or(0, |estimator| estimator.bitrate(session.edit()));
    state.set_source_mbps(mbps(bitrate));
    // The limits of a preset depend on the clip.
    if SHRINKING_PRESETS.contains(&state.get_preset()) {
        state.invoke_apply_preset(state.get_preset());
    }
}

fn mbps(bitrate: u64) -> i32 {
    (bitrate as f64 / 1e6).round() as i32
}

/// What the choices of the window mean for a video.
fn video_options(app: &App) -> ExportOptions {
    let state = app.ui.global::<ExportState>();
    let largest = export_job::largest(state.get_size_choice());
    ExportOptions {
        // Chat programs only play the first track.
        sounds: if state.get_separate_sounds() && largest.is_none() {
            SoundLayout::Separate
        } else {
            SoundLayout::Mixed
        },
        mixed_name: app.texts().get("editor.all_sounds"),
        only_copy: state.get_only_copy() && !state.get_encodes(),
        largest,
        limits: export_choices::limits(&state),
        quality: export_choices::quality(&state),
        sound_bitrate: export_choices::sound_bitrate(&state),
    }
}

/// Tells how large the file will be, and how its picture is encoded.
pub fn show_size(app: &App, session: &mut Session) {
    let estimate = session.estimator.as_ref().and_then(|estimator| {
        // Fails if the clip is too long for a size, which the panel tells.
        estimator.estimate(session.edit(), &video_options(app)).ok()
    });
    let size = estimate.map(|estimate| format!("≈ {}", app.texts().size(estimate.bytes)));
    let state = app.ui.global::<ExportState>();
    state.set_estimated_size(size.unwrap_or_default().into());
    let specs = estimate.map(|estimate| specs(app, &estimate));
    state.set_estimated_specs(specs.unwrap_or_default().into());
}

fn specs(app: &App, estimate: &Estimate) -> String {
    let Some(video) = estimate.video else {
        return app.texts().get("export.not_encoded");
    };
    let codec = match video.codec {
        VideoCodec::H264 => "H.264",
        VideoCodec::Hevc => "HEVC",
    };
    format!(
        "{codec} · {} × {} · {} FPS · {} Mbps",
        video.width,
        video.height,
        video.fps,
        mbps(video.bitrate).max(1)
    )
}

fn start(app: &App, session: &mut Session) {
    session.stop(app);
    prepare(app, session);
    let state = app.ui.global::<ExportState>();
    let largest = export_job::largest(state.get_size_choice());
    let is_too_long = largest.is_some_and(|largest| !can_fit(session.edit().length(), largest));
    if is_too_long && !state.get_sound_only() {
        // The panel tells why.
        state.set_options_visible(true);
        return;
    }
    reset(app);
    let (footage, edit) = (session.footage().clone(), session.edit().clone());
    let work = if state.get_sound_only() {
        Work::Sounds {
            footage,
            edit,
            options: sound_options(app),
        }
    } else {
        Work::Video {
            footage,
            edit,
            options: video_options(app),
        }
    };
    let task = Task {
        title: app.ui.global::<EditorState>().get_title().into(),
        game: session.game().to_owned(),
        work,
    };
    export_queue::push(app, task);
}

/// The same for files with nothing but the sounds.
fn sound_options(app: &App) -> SoundFileOptions {
    let state = app.ui.global::<ExportState>();
    SoundFileOptions {
        format: export_choices::sound_format(&state),
        sounds: if state.get_separate_files() {
            SoundLayout::Separate
        } else {
            SoundLayout::Mixed
        },
    }
}
