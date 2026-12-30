//! What the lists show of clips and folders.

use shadowcut_i18n::Texts;
use slint::{Image, Model};

use super::ClipsPage;
use crate::app::clock;
use crate::clip_files::ClipFile;
use crate::clip_library::{self, Game};
use crate::clip_texts::{self, game_title, summary};
use crate::drafts;
use crate::ui::{Clip, FileRow, GameView};

impl ClipsPage {
    /// What every list shows of a clip. They have their own titles.
    pub(super) fn view(&self, index: usize, file: &ClipFile, texts: &Texts) -> Clip {
        Clip {
            id: index as i32,
            details: clip_texts::details(file, texts).into(),
            length: self.length(file).into(),
            kind: clip_texts::sign(file.kind),
            was_cut: self.originals.borrow().contains(&file.path),
            has_draft: self.has_draft(file),
            favourite: self.favourites.contains(&file.path),
            preview: self.pictures.preview(&file.path),
            ..Clip::default()
        }
    }

    /// Changes what all lists show of a clip.
    pub(super) fn update(&self, index: usize, change: impl Fn(&mut Clip)) {
        let id = index as i32;
        self.grid.update(id, &change);
        for views in [&self.latest_views, &self.recent_views, &self.addable.views] {
            let row = views.iter().position(|clip| clip.id == id);
            if let Some((row, mut clip)) = row.and_then(|row| Some((row, views.row_data(row)?))) {
                change(&mut clip);
                views.set_row_data(row, clip);
            }
        }
    }

    pub(super) fn game_view(&self, game: &Game, files: &[ClipFile], texts: &Texts) -> GameView {
        GameView {
            key: game.key.as_str().into(),
            title: game_title(&game.title, texts).into(),
            details: summary(game.clips.len(), game.size, texts).into(),
            cover: self.game_picture(game, files),
            icon: self.game_icon(game),
            pinned: game.is_pinned,
            selected: self.folder_selection.contains(&game.key),
        }
    }

    /// What the list next to the editor shows of a folder.
    pub fn folder_row(&self, game: &Game, texts: &Texts) -> FileRow {
        let picture = self.game_icon(game);
        FileRow {
            key: game.key.as_str().into(),
            is_folder: true,
            id: -1,
            title: game_title(&game.title, texts).into(),
            picture: if picture.size().width > 0 {
                picture
            } else {
                self.game_picture(game, &self.files())
            },
            ..FileRow::default()
        }
    }

    /// The same for a clip. It is below its folder, which already has the name
    /// of the game.
    pub fn clip_row(&self, index: usize, texts: &Texts) -> FileRow {
        let file = &self.files()[index];
        let parts = [self.length(file), texts.size(file.size)];
        let parts = parts.into_iter().filter(|part| !part.is_empty());
        FileRow {
            key: clip_library::game_key(&file.game).into(),
            id: index as i32,
            title: clip_texts::row_title(file, texts).into(),
            kind: clip_texts::sign(file.kind),
            details: parts.collect::<Vec<_>>().join(" · ").into(),
            picture: self.pictures.preview(&file.path),
            has_draft: self.has_draft(file),
            ..FileRow::default()
        }
    }

    /// The chosen or original cover, or else the newest clip.
    pub(super) fn game_picture(&self, game: &Game, files: &[ClipFile]) -> Image {
        let cover = game.cover.as_ref();
        cover
            .and_then(|cover| self.pictures.cover(cover))
            .or_else(|| {
                let newest = *game.clips.first()?;
                Some(self.pictures.preview(&files[newest].path))
            })
            .unwrap_or_default()
    }

    pub(super) fn game_icon(&self, game: &Game) -> Image {
        let icon = game.icon.as_ref();
        icon.and_then(|icon| self.pictures.icon(icon))
            .unwrap_or_default()
    }

    pub(super) fn has_draft(&self, file: &ClipFile) -> bool {
        self.drafts.borrow().contains(&drafts::key(&file.path))
    }

    /// Such as `0:30`, or nothing until it is known.
    pub(super) fn length(&self, file: &ClipFile) -> String {
        let length = self.pictures.duration(&file.path);
        length.map_or_else(String::new, |length| {
            clock(length.as_secs_f64().round() as u64)
        })
    }
}
