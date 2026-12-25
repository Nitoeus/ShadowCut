use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use shadowcut_platform::app_data_folder;
use thiserror::Error;

use crate::settings::Settings;

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("could not read the settings: {0}")]
    Read(#[source] std::io::Error),
    #[error("could not save the settings: {0}")]
    Write(#[source] std::io::Error),
    #[error("could not save the settings: {0}")]
    Encode(#[from] serde_json::Error),
}

/// The settings file.
#[derive(Clone, Debug)]
pub struct SettingsStore {
    path: PathBuf,
}

impl SettingsStore {
    /// The file in the user's application data folder.
    pub fn for_user() -> Self {
        Self::at(app_data_folder().join("settings.json"))
    }

    pub fn at(path: PathBuf) -> Self {
        Self { path }
    }

    /// Reads the settings, or returns the defaults on the first start.
    ///
    /// A damaged file is kept under another name, so nothing is lost for good.
    pub fn load(&self) -> Result<Settings, ConfigError> {
        let text = match std::fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Settings::default()),
            Err(error) => return Err(ConfigError::Read(error)),
        };
        match serde_json::from_str::<Settings>(&text) {
            Ok(settings) => Ok(settings.sanitized()),
            Err(_) => {
                std::fs::rename(&self.path, self.path.with_extension("damaged.json"))
                    .map_err(ConfigError::Read)?;
                Ok(Settings::default())
            }
        }
    }

    /// Replaces the file in one step, so a crash never leaves half a file.
    pub fn save(&self, settings: &Settings) -> Result<(), ConfigError> {
        replace_file(&self.path, &serde_json::to_string_pretty(settings)?)
    }
}

/// Writes a file in one step, so a crash never leaves half of it.
pub fn replace_file(path: &Path, text: &str) -> Result<(), ConfigError> {
    let temporary = path.with_extension("new.json");
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(ConfigError::Write)?;
    }
    std::fs::write(&temporary, text).map_err(ConfigError::Write)?;
    std::fs::rename(&temporary, path).map_err(ConfigError::Write)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let folder =
                std::env::temp_dir().join(format!("shadowcut-{name}-{}", std::process::id()));
            Self(folder)
        }

        fn store(&self) -> SettingsStore {
            SettingsStore::at(self.0.join("settings.json"))
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn remembers_saved_settings() {
        let folder = Folder::new("saved");
        let store = folder.store();
        assert_eq!(store.load().unwrap(), Settings::default());
        let mut settings = Settings::default();
        settings.video.fps = 120;
        store.save(&settings).unwrap();
        assert_eq!(store.load().unwrap(), settings);
    }

    #[test]
    fn keeps_a_damaged_file_and_starts_fresh() {
        let folder = Folder::new("damaged");
        let store = folder.store();
        std::fs::create_dir_all(&folder.0).unwrap();
        std::fs::write(&store.path, "{ not json").unwrap();
        assert_eq!(store.load().unwrap(), Settings::default());
        let kept = std::fs::read_to_string(folder.0.join("settings.damaged.json")).unwrap();
        assert_eq!(kept, "{ not json");
    }
}
