use std::path::{Path, PathBuf};

use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
use windows::core::w;

use crate::processes::process_path;

/// Pictures of a game that Steam keeps, the wide ones first.
const COVERS: [&str; 4] = [
    "library_header.jpg",
    "header.jpg",
    "library_600x900.jpg",
    "library_capsule.jpg",
];

/// A game that Steam installed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SteamGame {
    pub id: u32,
    pub name: String,
    pub folder: PathBuf,
}

/// Lists the installed games. Empty without Steam.
pub fn steam_games() -> Vec<SteamGame> {
    let Some(steam) = steam_folder() else {
        return Vec::new();
    };
    let mut libraries = vec![steam.join("steamapps")];
    if let Ok(list) = std::fs::read_to_string(libraries[0].join("libraryfolders.vdf")) {
        for path in values(&list, "path") {
            let library = Path::new(&path).join("steamapps");
            if !libraries.contains(&library) {
                libraries.push(library);
            }
        }
    }
    let mut games: Vec<SteamGame> = Vec::new();
    for game in libraries.iter().flat_map(|library| games_in(library)) {
        if games.iter().all(|known| known.id != game.id) {
            games.push(game);
        }
    }
    games
}

/// The real name of a running game, which its program name often is not.
pub fn steam_name(process_id: u32) -> Option<String> {
    let program = process_path(process_id)?;
    steam_games()
        .into_iter()
        .find(|game| is_inside(&program, &game.folder))
        .map(|game| game.name)
}

/// The picture of a game in the library of Steam, if it was downloaded.
pub fn steam_cover(id: u32) -> Option<PathBuf> {
    let cache = steam_folder()?.join("appcache").join("librarycache");
    let own = cache.join(id.to_string());
    let mut folders = vec![own.clone()];
    // Newer versions of Steam put every picture into a folder of its own.
    if let Ok(entries) = std::fs::read_dir(&own) {
        folders.extend(entries.filter_map(|entry| Some(entry.ok()?.path())));
    }
    COVERS.iter().find_map(|name| {
        let older = cache.join(format!("{id}_{name}"));
        folders
            .iter()
            .map(|folder| folder.join(name))
            .chain([older])
            .find(|path| path.is_file())
    })
}

fn steam_folder() -> Option<PathBuf> {
    let mut buffer = [0u16; 1024];
    let mut size = size_of_val(&buffer) as u32;
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Valve\Steam"),
            w!("SteamPath"),
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut size),
        )
    }
    .ok()
    .ok()?;
    let length = buffer.iter().position(|&unit| unit == 0)?;
    // Steam writes the path with slashes, which Explorer does not understand.
    let path = String::from_utf16_lossy(&buffer[..length]).replace('/', r"\");
    Some(PathBuf::from(path))
}

fn games_in(library: &Path) -> Vec<SteamGame> {
    let Ok(entries) = std::fs::read_dir(library) else {
        return Vec::new();
    };
    entries
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            let name = path.file_name()?.to_str()?;
            if !name.starts_with("appmanifest_") || !name.ends_with(".acf") {
                return None;
            }
            let text = std::fs::read_to_string(&path).ok()?;
            let value = |key| values(&text, key).next();
            Some(SteamGame {
                id: value("appid")?.parse().ok()?,
                name: plain_name(&value("name")?),
                folder: library.join("common").join(value("installdir")?),
            })
        })
        .collect()
}

/// Reads the lines `"key" "value"` of Steam's files.
fn values<'a>(text: &'a str, key: &'a str) -> impl Iterator<Item = String> + 'a {
    text.lines().filter_map(move |line| {
        let mut parts = line.split('"').skip(1).step_by(2);
        (parts.next()? == key).then(|| parts.next().map(|value| value.replace(r"\\", r"\")))?
    })
}

fn plain_name(name: &str) -> String {
    let name = name.replace(['™', '®', '©'], "");
    name.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Windows does not distinguish between large and small letters in paths.
fn is_inside(path: &Path, folder: &Path) -> bool {
    let parts = |path: &Path| -> Vec<String> {
        path.components()
            .map(|part| part.as_os_str().to_string_lossy().to_lowercase())
            .collect()
    };
    parts(path).starts_with(&parts(folder))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_files_of_steam() {
        let text =
            "\"AppState\"\n{\n\t\"appid\"\t\t\"1091500\"\n\t\"name\"\t\t\"Cyberpunk 2077\"\n}";
        assert_eq!(values(text, "appid").collect::<Vec<_>>(), ["1091500"]);
        let text = "\t\t\"path\"\t\t\"D:\\\\Games\"\n\t\t\"path\"\t\t\"E:\\\\\"";
        assert_eq!(
            values(text, "path").collect::<Vec<_>>(),
            [r"D:\Games", r"E:\"]
        );
        assert_eq!(values(text, "missing").count(), 0);
    }

    #[test]
    fn leaves_out_trademarks() {
        assert_eq!(plain_name("NieR:Automata™"), "NieR:Automata");
        assert_eq!(plain_name("Call of Duty® 2"), "Call of Duty 2");
    }

    #[test]
    fn compares_whole_folder_names() {
        let folder = Path::new(r"c:/Steam/steamapps/common/Game");
        let inside = |path| is_inside(Path::new(path), folder);
        assert!(inside(r"C:\steam\steamapps\common\game\bin\Game.exe"));
        assert!(!inside(r"C:\steam\steamapps\common\Game 2\Game.exe"));
    }
}
