//! Pictures that the user chose for games. Kept next to the settings, so the
//! folders of the clips only contain videos.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use shadowcut_platform::{ENGINE_ENDINGS, app_data_folder};
use slint::{Rgb8Pixel, SharedPixelBuffer};

use crate::clip_library::letters;

/// What Windows can show without extra programs.
pub const FORMATS: [&str; 4] = ["jpg", "jpeg", "png", "bmp"];

pub fn chosen(game: &str) -> Option<PathBuf> {
    let folder = folder();
    // Once, the keys of games also had what their engine adds to the name.
    let older = ENGINE_ENDINGS.map(|ending| format!("{game}{}", letters(ending)));
    find(&folder, game).or_else(|| older.iter().find_map(|game| find(&folder, game)))
}

/// Copies a picture, so it stays when the original is moved.
pub fn choose(game: &str, picture: &Path) -> Result<()> {
    store(&folder(), game, picture)
}

/// Uses the middle of a picture from a video, which is wider than a cover.
pub fn use_picture(game: &str, picture: &SharedPixelBuffer<Rgb8Pixel>) -> Result<()> {
    replace(&folder(), game, "bmp", |target| {
        std::fs::write(target, bitmap(picture)).context("could not save the picture")
    })
}

fn folder() -> PathBuf {
    app_data_folder().join("covers")
}

fn find(folder: &Path, game: &str) -> Option<PathBuf> {
    FORMATS
        .iter()
        .map(|format| folder.join(format!("{game}.{format}")))
        .find(|path| path.is_file())
}

fn store(folder: &Path, game: &str, picture: &Path) -> Result<()> {
    let format = picture
        .extension()
        .map(|extension| extension.to_string_lossy().to_lowercase())
        .filter(|extension| FORMATS.contains(&extension.as_str()))
        .with_context(|| format!("not a picture: {}", picture.display()))?;
    replace(folder, game, &format, |target| {
        std::fs::copy(picture, target)
            .with_context(|| format!("could not copy {}", picture.display()))?;
        Ok(())
    })
}

fn replace(
    folder: &Path,
    game: &str,
    format: &str,
    write: impl FnOnce(&Path) -> Result<()>,
) -> Result<()> {
    std::fs::create_dir_all(folder)?;
    let target = folder.join(format!("{game}.{format}"));
    let older = find(folder, game).filter(|older| *older != target);
    write(&target)?;
    // Another format would be found first. It is only our own copy.
    if let Some(older) = older {
        std::fs::remove_file(older)?;
    }
    Ok(())
}

/// The middle of a picture in the shape of a folder card, five to three, as a BMP file.
fn bitmap(picture: &SharedPixelBuffer<Rgb8Pixel>) -> Vec<u8> {
    const HEADERS: u32 = 14 + 40;
    const BITS_PER_PIXEL: u16 = 24;
    let (full_width, height) = (picture.width(), picture.height());
    let width = (height * 5 / 3).clamp(1, full_width.max(1));
    let left = ((full_width - width) / 2) as usize;
    // Every line takes a multiple of four bytes.
    let line = (width * 3).next_multiple_of(4);
    let size = line * height;

    let mut file = Vec::with_capacity((HEADERS + size) as usize);
    file.extend(b"BM");
    for value in [HEADERS + size, 0, HEADERS, 40, width, height] {
        file.extend(value.to_le_bytes());
    }
    file.extend(1u16.to_le_bytes());
    file.extend(BITS_PER_PIXEL.to_le_bytes());
    for value in [0, size, 0, 0, 0, 0] {
        file.extend(value.to_le_bytes());
    }
    // The last line comes first.
    for pixels in picture.as_slice().chunks(full_width.max(1) as usize).rev() {
        let start = file.len();
        for pixel in &pixels[left..left + width as usize] {
            file.extend([pixel.b, pixel.g, pixel.r]);
        }
        file.resize(start + line as usize, 0);
    }
    file
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cuts_a_cover_out_of_the_middle() {
        let mut picture = SharedPixelBuffer::<Rgb8Pixel>::new(6, 3);
        for (index, pixel) in picture.make_mut_slice().iter_mut().enumerate() {
            *pixel = Rgb8Pixel::new(index as u8, 100, 200);
        }
        let file = bitmap(&picture);
        // Five of six columns, and every line filled up to sixteen bytes.
        assert_eq!(file.len(), 54 + 3 * 16);
        assert_eq!(file[2..6], 102u32.to_le_bytes());
        assert_eq!(file[18..26], [5, 0, 0, 0, 3, 0, 0, 0]);
        assert_eq!(file[54..60], [200, 100, 12, 200, 100, 13]);
        assert_eq!(file[69], 0);
        assert_eq!(file[86..92], [200, 100, 0, 200, 100, 1]);
    }

    #[test]
    fn a_new_picture_replaces_the_old_one() {
        let folder = std::env::temp_dir().join(format!("shadowcut-covers-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let picture = |name: &str| {
            let path = folder.join(name);
            std::fs::write(&path, name).unwrap();
            path
        };
        let target = folder.join("covers");
        assert_eq!(find(&target, "game"), None);
        store(&target, "game", &picture("first.jpg")).unwrap();
        store(&target, "game", &picture("second.PNG")).unwrap();
        assert_eq!(find(&target, "game"), Some(target.join("game.png")));
        assert!(store(&target, "game", &picture("notes.txt")).is_err());
        assert!(folder.join("first.jpg").exists());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
