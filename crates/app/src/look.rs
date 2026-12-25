//! How the window looks and moves. The service does not need to know.

use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::{Deserialize, Serialize};
use shadowcut_config::replace_file;
use shadowcut_platform::app_data_folder;
use slint::ComponentHandle;

use crate::app::{App, with_app};
use crate::clip_library::SortOrder;
use crate::ui::{LookState, OpenModules};
use crate::{accent, clips_page, live_preview};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Look {
    live_previews: bool,
    game_colors: bool,
    online_pictures: bool,
    /// The parts of the editor, in units of the window. 0 is the usual size.
    files_width: f32,
    timeline_height: f32,
    properties_width: f32,
    shows_properties: bool,
    open_modules: Modules,
    /// Which clips come first, as a number of the window.
    clip_order: i32,
}

/// Which parts of the properties are open.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Modules {
    place: bool,
    color: bool,
    zoom: bool,
    fade: bool,
    sound: bool,
}

impl Default for Modules {
    fn default() -> Self {
        Self {
            place: true,
            color: true,
            zoom: false,
            fade: false,
            sound: false,
        }
    }
}

impl From<Modules> for OpenModules {
    fn from(open: Modules) -> Self {
        Self {
            place: open.place,
            color: open.color,
            zoom: open.zoom,
            fade: open.fade,
            sound: open.sound,
        }
    }
}

impl From<OpenModules> for Modules {
    fn from(open: OpenModules) -> Self {
        Self {
            place: open.place,
            color: open.color,
            zoom: open.zoom,
            fade: open.fade,
            sound: open.sound,
        }
    }
}

impl Default for Look {
    fn default() -> Self {
        Self {
            live_previews: true,
            game_colors: true,
            online_pictures: true,
            files_width: 0.0,
            timeline_height: 0.0,
            properties_width: 0.0,
            shows_properties: true,
            open_modules: Modules::default(),
            clip_order: 0,
        }
    }
}

pub fn connect(app: &App) {
    let state = app.ui.global::<LookState>();
    let look = read(&file());
    state.set_live_previews(look.live_previews);
    state.set_game_colors(look.game_colors);
    state.set_online_pictures(look.online_pictures);
    state.set_files_width(look.files_width);
    state.set_timeline_height(look.timeline_height);
    state.set_properties_width(look.properties_width);
    state.set_shows_properties(look.shows_properties);
    state.set_open_modules(look.open_modules.into());
    state.on_changed(|| with_app(changed));

    let order = SortOrder::from_index(look.clip_order);
    state.set_clip_order(order.index());
    app.clips.order.set(order);
    state.on_order_changed(|| {
        with_app(|app| {
            let index = app.ui.global::<LookState>().get_clip_order();
            app.clips.order.set(SortOrder::from_index(index));
            changed(app);
            clips_page::show(app);
        });
    });
}

fn changed(app: &App) {
    let state = app.ui.global::<LookState>();
    let look = Look {
        live_previews: state.get_live_previews(),
        game_colors: state.get_game_colors(),
        online_pictures: state.get_online_pictures(),
        files_width: state.get_files_width(),
        timeline_height: state.get_timeline_height(),
        properties_width: state.get_properties_width(),
        shows_properties: state.get_shows_properties(),
        open_modules: state.get_open_modules().into(),
        clip_order: state.get_clip_order(),
    };
    if !look.live_previews {
        live_preview::stop(app);
    }
    accent::show(app);
    clips_page::look_for_covers(app);
    if let Err(error) = write(&file(), look) {
        clips_page::report(&error);
    }
}

fn file() -> PathBuf {
    app_data_folder().join("look.json")
}

fn read(file: &Path) -> Look {
    std::fs::read_to_string(file)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn write(file: &Path, look: Look) -> Result<()> {
    Ok(replace_file(file, &serde_json::to_string(&look)?)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_what_was_changed() {
        let folder = std::env::temp_dir().join(format!("shadowcut-look-{}", std::process::id()));
        let file = folder.join("look.json");
        assert_eq!(read(&file), Look::default());
        let calm = Look {
            live_previews: false,
            files_width: 320.5,
            ..Look::default()
        };
        write(&file, calm).unwrap();
        assert_eq!(read(&file), calm);
        // From before the sizes were remembered.
        std::fs::write(&file, r#"{"live_previews":false,"game_colors":true}"#).unwrap();
        assert_eq!(read(&file).files_width, 0.0);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
