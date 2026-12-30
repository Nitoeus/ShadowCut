//! The window: shows and changes what the background service does.
#![windows_subsystem = "windows"]

mod accent;
mod app;
mod app_colors;
mod app_icons;
mod choices;
mod clip_bin;
mod clip_drag;
mod clip_files;
mod clip_folders;
mod clip_grid;
mod clip_library;
mod clip_menu;
mod clip_moves;
mod clip_pictures;
mod clip_selection;
mod clip_texts;
mod clips_page;
mod covers;
mod drafts;
mod editor;
mod export_choices;
mod export_job;
mod export_queue;
mod favourites;
mod folder_selection;
mod icon_color;
mod key_names;
mod leaving;
mod live_preview;
mod look;
mod microphones;
mod monitors;
mod online_covers;
mod pinned_folders;
mod presets;
mod preview_sound;
mod quit;
mod recording;
mod service;
mod settings_page;
mod shell;
mod single_instance;
mod sound_look;
mod title_bar;
mod toast;
mod update;
mod video_choices;
mod viewer;
mod window_frame;
mod window_place;
mod windows_look;

use anyhow::Result;

mod ui {
    slint::include_modules!();
}

fn main() -> Result<()> {
    if std::env::args().any(|argument| argument == quit::ARGUMENT) {
        return quit::quit_everything();
    }
    let Some(_instance) = single_instance::acquire()? else {
        return Ok(());
    };
    app::run()
}
