//! Learns the colors of apps from their icons.

use std::cell::{Ref, RefCell};

use shadowcut_config::{AppColorStore, AppColors};
use shadowcut_platform::{ComGuard, find_program};

use crate::app::{App, in_window};
use crate::icon_color::main_color;
use crate::sound_look::is_known_brand;
use crate::{editor, settings_page, shell};

const ICON_SIZE: i32 = 48;

/// The colors that were found so far.
pub struct LearnedColors {
    store: AppColorStore,
    colors: RefCell<AppColors>,
}

impl LearnedColors {
    pub fn for_user() -> Self {
        let store = AppColorStore::for_user();
        Self {
            colors: RefCell::new(store.load()),
            store,
        }
    }

    pub fn get(&self) -> Ref<'_, AppColors> {
        self.colors.borrow()
    }

    fn add(&self, found: AppColors) {
        let mut colors = self.colors.borrow_mut();
        colors.extend(found);
        // If this fails, they are found again the next time.
        let _ = self.store.save(&colors);
    }
}

/// Looks for the icons of apps without a color. Only running apps can be found.
pub fn learn(app: &App, mut names: Vec<String>) {
    {
        let colors = app.colors.get();
        names
            .iter_mut()
            .for_each(|name| *name = name.to_lowercase());
        names.retain(|name| !is_known_brand(name) && !colors.contains_key(name));
    }
    if names.is_empty() {
        return;
    }
    std::thread::spawn(move || {
        let _com = ComGuard::for_shell();
        let found: AppColors = names
            .into_iter()
            .filter_map(|name| {
                let icon = shell::icon(&find_program(&name)?, ICON_SIZE)?;
                Some((name, main_color(icon.as_slice())?))
            })
            .collect();
        if found.is_empty() {
            return;
        }
        in_window(move |app| {
            app.colors.add(found);
            settings_page::show(app);
            editor::update_colors(app);
        });
    });
}
