//! Sorts the clips by game. A folder of the user counts as one, too.

use std::cmp::Reverse;
use std::path::PathBuf;

use shadowcut_platform::{ENGINE_ENDINGS, SteamGame, steam_cover, without_engine};

use crate::clip_files::{ClipFile, ClipKind, DESKTOP, Found};
use crate::{covers, online_covers};

/// A game with all of its clips.
#[derive(Clone, Debug)]
pub struct Game {
    pub key: String,
    pub title: String,
    /// Where clips go that the user moves to the game.
    pub folder: PathBuf,
    /// Places in the list of all clips, newest first. May be empty.
    pub clips: Vec<usize>,
    pub size: u64,
    pub cover: Option<PathBuf>,
    /// Its number on Steam, if it is installed there.
    pub steam: Option<u32>,
    /// Something was recorded in it. Other folders are only sorted by the user,
    /// and what they are called stays private.
    pub is_real: bool,
    /// Something that has the icon of the game.
    pub icon: Option<PathBuf>,
    /// Stays in front of the others.
    pub is_pinned: bool,
}

impl Game {
    fn new(name: &str, folder: PathBuf, steam: &[SteamGame], pinned: &[String]) -> Self {
        let key = game_key(name);
        let known = steam.iter().find(|game| game_key(&game.name) == key);
        Self {
            title: known.map_or_else(|| without_engine(name).to_owned(), |game| game.name.clone()),
            cover: covers::chosen(&key)
                .or_else(|| steam_cover(known?.id))
                .or_else(|| online_covers::known(&key)),
            steam: known.map(|game| game.id),
            is_real: known.is_some(),
            icon: None,
            is_pinned: pinned.contains(&key),
            folder,
            clips: Vec::new(),
            size: 0,
            key,
        }
    }
}

/// Which clips come first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SortOrder {
    #[default]
    Newest,
    Oldest,
    Largest,
    Smallest,
    Name,
}

impl SortOrder {
    /// In the order of the window.
    const ALL: [Self; 5] = [
        Self::Newest,
        Self::Oldest,
        Self::Largest,
        Self::Smallest,
        Self::Name,
    ];

    pub fn from_index(index: i32) -> Self {
        let order = usize::try_from(index).ok().and_then(|i| Self::ALL.get(i));
        order.copied().unwrap_or_default()
    }

    pub fn index(self) -> i32 {
        let place = Self::ALL.iter().position(|order| *order == self);
        place.unwrap_or(0) as i32
    }

    /// Whether clips of the same day stay together.
    pub fn is_by_time(self) -> bool {
        matches!(self, Self::Newest | Self::Oldest)
    }

    /// Sorts places in `files`, which has the newest ones first. Equal clips
    /// keep that order.
    pub fn sort(
        self,
        files: &[ClipFile],
        clips: &mut [usize],
        title: impl Fn(&ClipFile) -> String,
    ) {
        clips.sort_unstable();
        match self {
            Self::Newest => {}
            Self::Oldest => clips.reverse(),
            Self::Largest => clips.sort_by_key(|&index| Reverse(files[index].size)),
            Self::Smallest => clips.sort_by_key(|&index| files[index].size),
            Self::Name => clips.sort_by_cached_key(|&index| plain(&title(&files[index]))),
        }
    }
}

/// What the user wants to see.
#[derive(Clone, Debug, Default)]
pub struct Filter {
    pub game: Option<String>,
    pub search: String,
}

/// The same for all spellings of a game, such as `Cyberpunk 2077` and the name
/// of its program, `Cyberpunk2077`.
pub fn game_key(name: &str) -> String {
    let key = letters(name);
    if key.is_empty() {
        return name.to_lowercase();
    }
    // Also finds the ending in keys that were stored with it.
    let ending = ENGINE_ENDINGS.map(letters);
    let plain = ending.iter().find_map(|ending| key.strip_suffix(ending));
    match plain {
        Some(plain) if !plain.is_empty() => plain.to_owned(),
        _ => key,
    }
}

/// What is left of a name in its key.
pub fn letters(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Lists the games: first those in `pinned`, in that order, then the last played
/// ones, and at the end empty folders by name.
pub fn games(found: &Found, steam: &[SteamGame], pinned: &[String]) -> Vec<Game> {
    let mut games: Vec<Game> = Vec::new();
    for (index, file) in found.clips.iter().enumerate() {
        let key = game_key(&file.game);
        let known = games.iter().position(|game| game.key == key);
        let place = known.unwrap_or_else(|| {
            let folder = file.own_folder().unwrap_or_default();
            games.push(Game::new(&file.game, folder, steam, pinned));
            games.len() - 1
        });
        // Recordings start with the name of their game, but what comes from the
        // editor with the name of its folder.
        let is_recorded = matches!(file.kind, ClipKind::Recording | ClipKind::Replay)
            && file.has_date()
            && file.game != DESKTOP;
        games[place].is_real |= is_recorded && game_key(&file.title) == games[place].key;
        games[place].clips.push(index);
        games[place].size += file.size;
    }
    for folder in &found.folders {
        let name = folder.file_name().unwrap_or_default().to_string_lossy();
        let key = game_key(&name);
        match games.iter_mut().find(|game| game.key == key) {
            // Its newest clip is still in an older folder.
            Some(game) if !found.folders.contains(&game.folder) => game.folder = folder.clone(),
            Some(_) => {}
            None => games.push(Game::new(&name, folder.clone(), steam, pinned)),
        }
    }
    let names: Vec<String> = games.iter().map(|game| plain(&game.title)).collect();
    let mut order: Vec<usize> = (0..games.len()).collect();
    order.sort_by_key(|&index| {
        let game = &games[index];
        let pin = pinned.iter().position(|key| *key == game.key);
        let is_empty = game.clips.is_empty();
        (
            pin.unwrap_or(usize::MAX),
            is_empty,
            is_empty.then_some(&names[index]),
        )
    });
    order
        .into_iter()
        .map(|index| games[index].clone())
        .collect()
}

/// The places of the wanted clips in `files`. `shown` is what the user sees of a
/// clip, such as its date, which is written in another way in its name.
pub fn select(
    files: &[ClipFile],
    filter: &Filter,
    shown: impl Fn(&ClipFile) -> String,
) -> Vec<usize> {
    let words = words(&filter.search);
    let is_wanted = |file: &ClipFile| {
        filter
            .game
            .as_ref()
            .is_none_or(|key| *key == game_key(&file.game))
            && (words.is_empty()
                || contains_all(
                    &format!("{} {} {}", file.game, shown(file), file.name()),
                    &words,
                ))
    };
    (0..files.len())
        .filter(|&index| is_wanted(&files[index]))
        .collect()
}

fn words(search: &str) -> Vec<String> {
    search.split_whitespace().map(plain).collect()
}

fn contains_all(text: &str, words: &[String]) -> bool {
    let text = plain(text);
    words.iter().all(|word| text.contains(word))
}

/// Turkish has four kinds of i. Finds them all, whatever keyboard is used.
fn plain(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .filter(|&c| c != '\u{307}')
        .map(|c| if c == 'ı' { 'i' } else { c })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::time::SystemTime;

    use super::*;

    fn file(game: &str, kind: ClipKind, size: u64) -> ClipFile {
        ClipFile {
            path: PathBuf::from(format!("{game} 2026-12-22 21.15.04.mp4")),
            kind,
            game: game.to_owned(),
            title: game.to_owned(),
            modified: SystemTime::UNIX_EPOCH,
            size,
        }
    }

    fn files() -> Vec<ClipFile> {
        vec![
            file("Cyberpunk 2077", ClipKind::Replay, 5),
            file("Işık", ClipKind::Edited, 1),
            file("Cyberpunk2077", ClipKind::Recording, 7),
        ]
    }

    fn found(clips: Vec<ClipFile>) -> Found {
        Found {
            clips,
            ..Found::default()
        }
    }

    #[test]
    fn puts_different_spellings_together() {
        let games = games(&found(files()), &[], &[]);
        assert_eq!(games.len(), 2);
        assert_eq!(games[0].title, "Cyberpunk 2077");
        assert_eq!(
            (games[0].clips.as_slice(), games[0].size),
            ([0, 2].as_slice(), 12)
        );
    }

    #[test]
    fn prefers_the_name_on_steam() {
        let steam = [SteamGame {
            id: 0,
            name: "ELDEN RING".to_owned(),
            folder: PathBuf::new(),
        }];
        let clips = vec![file("eldenring", ClipKind::Replay, 1)];
        let games = games(&found(clips), &steam, &[]);
        assert_eq!(games[0].title, "ELDEN RING");
    }

    #[test]
    fn folders_of_the_user_are_not_games() {
        let named = |title: &str, kind| ClipFile {
            title: title.to_owned(),
            ..file("Best", kind, 1)
        };
        let is_real = |clip| games(&found(vec![clip]), &[], &[])[0].is_real;
        assert!(is_real(file("Racer", ClipKind::Replay, 1)));
        assert!(!is_real(file(DESKTOP, ClipKind::Recording, 1)));
        // Moved there, and cut there.
        assert!(!is_real(named("Racer", ClipKind::Replay)));
        assert!(!is_real(named("Best", ClipKind::Edited)));
    }

    #[test]
    fn pinned_folders_come_first_and_empty_ones_last() {
        let found = Found {
            clips: files(),
            folders: [r"V\zoo", r"V\Best", r"V\Cyberpunk2077", r"V\Işık"]
                .map(PathBuf::from)
                .to_vec(),
            ..Found::default()
        };
        let order = |pinned: &[&str]| -> Vec<String> {
            let pinned: Vec<String> = pinned.iter().map(|key| (*key).to_owned()).collect();
            let games = games(&found, &[], &pinned);
            games.into_iter().map(|game| game.title).collect()
        };
        assert_eq!(order(&[]), ["Cyberpunk 2077", "Işık", "Best", "zoo"]);
        assert_eq!(
            order(&["zoo", "gone", &game_key("Işık")]),
            ["zoo", "Işık", "Cyberpunk 2077", "Best"]
        );
        let games = games(&found, &[], &[]);
        assert_eq!(games[0].folder, Path::new(r"V\Cyberpunk2077"));
        assert!(games[2].clips.is_empty() && games[2].size == 0);
    }

    #[test]
    fn filters_by_game_and_words() {
        let title = |file: &ClipFile| file.game.replace("Cyberpunk", "Night City");
        let found = |filter| select(&files(), &filter, title);
        assert_eq!(found(Filter::default()), [0, 1, 2]);
        let filter = Filter {
            game: Some("cyberpunk2077".to_owned()),
            ..Filter::default()
        };
        assert_eq!(found(filter), [0, 2]);
        let search = |search: &str| Filter {
            search: search.to_owned(),
            ..Filter::default()
        };
        assert_eq!(found(search("2026-12 cyber")), [0, 2]);
        assert_eq!(found(search("night")), [0, 2]);
        assert!(found(search("isik")).is_empty());
        assert_eq!(found(search("IŞIK")), [1]);
        assert_eq!(found(search("ışı")), [1]);
    }

    #[test]
    fn finds_a_clip_by_its_date_in_the_form_that_is_shown() {
        let turkish = "22.12.2026 21:15 22 Aralık 2026 Salı Dün";
        let english = "12/22/2026 9:15 PM Tuesday, December 22, 2026 Yesterday";
        for (shown, search) in [
            (turkish, "22.12"),
            (turkish, "21:15"),
            (turkish, "22.12.2026 21:15"),
            (turkish, "aralik salı"),
            (turkish, "dün"),
            (english, "12/22"),
            (english, "9:15"),
            (english, "12/22/2026 9:15 pm"),
            (english, "december tuesday"),
            (english, "Yesterday"),
        ] {
            let filter = Filter {
                search: search.to_owned(),
                ..Filter::default()
            };
            let shown = |file: &ClipFile| match file.kind {
                ClipKind::Edited => shown.to_owned(),
                _ => String::new(),
            };
            assert_eq!(select(&files(), &filter, shown), [1], "{search}");
        }
    }

    #[test]
    fn sorts_the_clips() {
        let files = files();
        let sorted = |index| {
            let mut clips = vec![2, 0, 1];
            SortOrder::from_index(index).sort(&files, &mut clips, |file| file.game.clone());
            clips
        };
        assert_eq!(sorted(0), [0, 1, 2]);
        assert_eq!(sorted(1), [2, 1, 0]);
        assert_eq!(sorted(2), [2, 0, 1]);
        assert_eq!(sorted(3), [1, 0, 2]);
        assert_eq!(sorted(4), [0, 2, 1]);
        assert_eq!(SortOrder::from_index(-1), SortOrder::Newest);
        assert_eq!(SortOrder::from_index(9), SortOrder::Newest);
    }

    #[test]
    fn programs_and_games_have_the_same_key() {
        let key = game_key("VALORANT-Win64-Shipping");
        assert_eq!(key, game_key("Valorant"));
        assert_eq!(game_key("valorantwin64shipping"), key);
        let clips = vec![
            file("VALORANT-Win64-Shipping", ClipKind::Replay, 1),
            file("VALORANT", ClipKind::Replay, 1),
        ];
        let games = games(&found(clips), &[], &[]);
        assert_eq!((games.len(), games[0].title.as_str()), (1, "VALORANT"));
        assert!(games[0].is_real);
    }

    #[test]
    fn names_without_letters_stay_different() {
        assert_ne!(game_key("???"), game_key("!!!"));
        assert_eq!(game_key("Elden Ring"), game_key("ELDEN-RING"));
    }
}
