use std::path::{Path, PathBuf};

use windows::Win32::System::SystemInformation::GetLocalTime;

const DESKTOP: &str = "Desktop";
const LONGEST_NAME: usize = 60;
/// Leaves room for the folders, because Windows limits the whole path.
const LONGEST_TITLE: usize = 150;

/// Chooses a path that does not exist yet, such as
/// `Game\Game 2026-12-22 21.15.04 Replay.mp4`, and creates its folder. Every
/// game has a folder of its own.
pub fn new_file(folder: &Path, kind: &str, game: Option<&str>) -> std::io::Result<PathBuf> {
    new_path(folder, kind, game, "mp4")
}

/// Like [`new_file`], for a picture.
pub fn new_picture(folder: &Path, kind: &str, game: Option<&str>) -> std::io::Result<PathBuf> {
    new_path(folder, kind, game, "png")
}

/// Like [`new_file`], for sounds without a picture.
pub fn new_sound(
    folder: &Path,
    kind: &str,
    game: Option<&str>,
    extension: &str,
) -> std::io::Result<PathBuf> {
    new_path(folder, kind, game, extension)
}

fn new_path(
    folder: &Path,
    kind: &str,
    game: Option<&str>,
    extension: &str,
) -> std::io::Result<PathBuf> {
    let game = safe_name(game);
    let folder = folder.join(&game);
    std::fs::create_dir_all(&folder)?;
    Ok(free_path(
        &folder,
        &format!("{game} {} {kind}", local_time()),
        extension,
    ))
}

/// Never overwrites a file, even with two clips in the same second.
fn free_path(folder: &Path, name: &str, extension: &str) -> PathBuf {
    let first = folder.join(format!("{name}.{extension}"));
    if !first.exists() {
        return first;
    }
    (2u32..)
        .map(|number| folder.join(format!("{name} ({number}).{extension}")))
        .find(|path| !path.exists())
        .expect("one of four billion names is free")
}

fn safe_name(game: Option<&str>) -> String {
    game.and_then(clean_name)
        .unwrap_or_else(|| DESKTOP.to_owned())
}

/// Removes what Windows forbids in the name of a file or folder. `None` if
/// nothing is left.
pub fn clean_name(name: &str) -> Option<String> {
    clean(name, LONGEST_NAME)
}

/// Like [`clean_name`], for what the user calls a file. It may be longer.
pub fn clean_title(title: &str) -> Option<String> {
    clean(title, LONGEST_TITLE)
}

fn clean(name: &str, longest: usize) -> Option<String> {
    let name: String = name
        .chars()
        .filter(|c| !c.is_control() && !r#"<>:"/\|?*"#.contains(*c))
        .take(longest)
        .collect();
    // Windows drops dots at the end of a folder's name.
    let name = name.trim().trim_end_matches(['.', ' ']);
    (!name.is_empty()).then(|| name.to_owned())
}

fn local_time() -> String {
    let now = unsafe { GetLocalTime() };
    format!(
        "{:04}-{:02}-{:02} {:02}.{:02}.{:02}",
        now.wYear, now.wMonth, now.wDay, now.wHour, now.wMinute, now.wSecond
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removes_characters_that_windows_forbids() {
        assert_eq!(safe_name(Some("Game: The \"Best\"?")), "Game The Best");
        assert_eq!(safe_name(Some("???")), "Desktop");
        assert_eq!(safe_name(Some("Wait. . .")), "Wait");
        assert_eq!(safe_name(None), "Desktop");
        let long = "a".repeat(100);
        assert_eq!(clean_title(&long), Some(long.clone()));
        assert_eq!(clean_name(&long).unwrap().len(), LONGEST_NAME);
    }

    #[test]
    fn puts_every_game_into_its_own_folder() {
        let folder = std::env::temp_dir().join(format!("shadowcut-games-{}", std::process::id()));
        let path = new_file(&folder, "Replay", Some("Elden Ring")).unwrap();
        assert_eq!(path.parent().unwrap(), folder.join("Elden Ring"));
        let name = path.file_name().unwrap().to_string_lossy();
        assert!(name.starts_with("Elden Ring 2") && name.ends_with(" Replay.mp4"));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn never_reuses_a_name() {
        let folder = std::env::temp_dir().join(format!("shadowcut-names-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let first = free_path(&folder, "clip", "mp4");
        std::fs::write(&first, "").unwrap();
        assert_eq!(
            free_path(&folder, "clip", "mp4"),
            folder.join("clip (2).mp4")
        );
        std::fs::remove_dir_all(folder).unwrap();
    }
}
