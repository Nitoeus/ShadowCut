use std::collections::BTreeMap;
use std::path::PathBuf;

use shadowcut_platform::app_data_folder;

use crate::store::{ConfigError, replace_file};

/// Colors by the program name of the app, as `0xRRGGBB`.
pub type AppColors = BTreeMap<String, u32>;

/// Remembers the colors of apps, because an app may not run when its clip is
/// opened.
#[derive(Clone, Debug)]
pub struct AppColorStore {
    path: PathBuf,
}

impl AppColorStore {
    /// The file next to the settings.
    pub fn for_user() -> Self {
        Self::at(app_data_folder().join("app-colors.json"))
    }

    pub fn at(path: PathBuf) -> Self {
        Self { path }
    }

    /// Empty if there is no usable file. Everything in it can be found again.
    pub fn load(&self) -> AppColors {
        std::fs::read_to_string(&self.path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, colors: &AppColors) -> Result<(), ConfigError> {
        replace_file(&self.path, &serde_json::to_string_pretty(colors)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_colors_and_survives_damage() {
        let folder = std::env::temp_dir().join(format!("shadowcut-colors-{}", std::process::id()));
        let store = AppColorStore::at(folder.join("app-colors.json"));
        assert!(store.load().is_empty());
        let colors = AppColors::from([("winamp".to_owned(), 0xF0_80_20)]);
        store.save(&colors).unwrap();
        assert_eq!(store.load(), colors);
        std::fs::write(&store.path, "{ not json").unwrap();
        assert!(store.load().is_empty());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
