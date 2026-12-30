use std::collections::HashSet;
use std::fs::{DirEntry, OpenOptions};
use std::io::{self, ErrorKind};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use shadowcut_config::{
    CUT, OLD_CLIPS_FOLDER, OLD_RECORDINGS_FOLDER, OLD_REPLAYS_FOLDER, RECORDING, REPLAY,
};
use shadowcut_platform::{VideoId, clean_name, clean_title, sources_of};

/// Stands for the game of clips that do not tell which one it was.
pub const NO_GAME: &str = "Other";
/// The folder of clips without a game in full screen.
pub const DESKTOP: &str = "Desktop";

const KINDS: [(&str, ClipKind); 3] = [
    (RECORDING, ClipKind::Recording),
    (REPLAY, ClipKind::Replay),
    (CUT, ClipKind::Edited),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipKind {
    Recording,
    Replay,
    /// Cut in the editor.
    Edited,
    /// Put into the folder or renamed by the user.
    Unknown,
}

#[derive(Clone, Debug)]
pub struct ClipFile {
    pub path: PathBuf,
    pub kind: ClipKind,
    pub game: String,
    /// The name of the game, or what the user called the file.
    pub title: String,
    pub modified: SystemTime,
    pub size: u64,
}

impl ClipFile {
    /// The name of the file without its extension.
    pub fn name(&self) -> String {
        let name = self.path.file_stem().unwrap_or_default();
        name.to_string_lossy().into_owned()
    }

    /// Whether the name tells when the clip was made. That part stays when the
    /// clip gets another name, and with it the kind of the clip.
    pub fn has_date(&self) -> bool {
        read_name(&self.name()).0.is_some()
    }

    /// The older folders are shared by all games. There, a clip with another
    /// name would lose its game, so it moves to the folder of the game.
    pub fn moves_when_renamed(&self) -> bool {
        self.has_date() && self.path.parent().and_then(old_kind).is_some()
    }

    /// The path after renaming. `None` if nothing of the name can be used.
    pub fn renamed(&self, title: &str) -> Option<PathBuf> {
        let title = clean_title(title)?;
        let name = self.name_with_kind();
        let ending = read_name(&name).0.map_or("", |old| &name[old.len()..]);
        let mut folder = self.path.parent()?.to_owned();
        if self.moves_when_renamed() {
            folder = folder.parent()?.join(clean_name(&self.game)?);
        }
        let extension = self.path.extension()?.to_string_lossy();
        Some(folder.join(format!("{title}{ending}.{extension}")))
    }

    /// The path in the folder of another game.
    pub fn moved_to(&self, folder: &Path) -> PathBuf {
        let extension = self.path.extension().unwrap_or_default();
        folder.join(format!(
            "{}.{}",
            self.name_with_kind(),
            extension.to_string_lossy()
        ))
    }

    /// Outside of the older folders, only the name can tell the kind.
    fn name_with_kind(&self) -> String {
        let mut name = self.name();
        if let (Some(title), None) = read_name(&name)
            && self.moves_when_renamed()
            && let Some((word, _)) = KINDS.iter().find(|(_, kind)| *kind == self.kind)
        {
            let title = title.len();
            let number = name[title..].find(" (").map_or(name.len(), |at| title + at);
            name.insert_str(number, &format!(" {word}"));
        }
        name
    }

    /// The folder of the game, where others can join the clip.
    pub fn own_folder(&self) -> Option<PathBuf> {
        let folder = self.path.parent()?;
        if old_kind(folder).is_none() {
            return Some(folder.to_owned());
        }
        Some(folder.parent()?.join(clean_name(&self.game)?))
    }
}

/// What the older folders contain.
fn old_kind(folder: &Path) -> Option<ClipKind> {
    match folder.file_name()?.to_string_lossy().as_ref() {
        OLD_RECORDINGS_FOLDER => Some(ClipKind::Recording),
        OLD_REPLAYS_FOLDER => Some(ClipKind::Replay),
        OLD_CLIPS_FOLDER => Some(ClipKind::Edited),
        _ => None,
    }
}

/// Whether a new folder with this name would be taken for one of the older ones.
pub fn is_reserved(folder: &Path) -> bool {
    let name = folder.file_name().unwrap_or_default().to_string_lossy();
    [OLD_RECORDINGS_FOLDER, OLD_REPLAYS_FOLDER, OLD_CLIPS_FOLDER]
        .iter()
        .any(|reserved| name.eq_ignore_ascii_case(reserved))
}

/// What the folder of all clips contains.
#[derive(Default)]
pub struct Found {
    /// All finished clips, newest first.
    pub clips: Vec<ClipFile>,
    /// The folders of games and those of the user, also empty ones.
    pub folders: Vec<PathBuf>,
    /// The recordings and replays from which one of the other clips was cut.
    pub originals: HashSet<PathBuf>,
}

/// Lists clips and folders. Every game has its own folder. Gives up and returns
/// nothing as soon as nobody waits for the answer.
pub fn find(folder: &Path, is_wanted: impl Fn() -> bool) -> io::Result<Option<Found>> {
    let mut found = Found::default();
    let entries = match std::fs::read_dir(folder) {
        Err(error) if error.kind() == ErrorKind::NotFound && can_be_created(folder) => {
            return Ok(Some(found));
        }
        entries => entries?,
    };
    for entry in entries {
        if !is_wanted() {
            return Ok(None);
        }
        let entry = entry?;
        let folder = entry.path();
        if !folder.is_dir() || is_hidden(&entry) {
            continue;
        }
        let mut clips = in_folder(&folder);
        if old_kind(&folder).is_none() && (!clips.is_empty() || has_nothing_else(&folder)) {
            found.folders.push(folder);
        }
        found.clips.append(&mut clips);
    }
    found
        .clips
        .sort_by_key(|clip| std::cmp::Reverse(clip.modified));
    if !is_wanted() {
        return Ok(None);
    }
    found.originals = originals(&found.clips);
    Ok(Some(found))
}

/// The folder does not exist before the first clip is saved. If the one around
/// it is missing as well, it is probably on a drive that is not connected.
fn can_be_created(folder: &Path) -> bool {
    folder.parent().is_some_and(Path::is_dir)
}

/// Which clips were cut, and still have what was cut from them. Cut clips
/// never count, even if they were cut again.
fn originals(clips: &[ClipFile]) -> HashSet<PathBuf> {
    let (cuts, others): (Vec<_>, Vec<_>) =
        clips.iter().partition(|clip| clip.kind == ClipKind::Edited);
    let sources: HashSet<VideoId> = cuts.iter().flat_map(|cut| sources_of(&cut.path)).collect();
    if sources.is_empty() {
        return HashSet::new();
    }
    let was_cut = |clip: &&ClipFile| {
        let metadata = std::fs::metadata(&clip.path);
        metadata.is_ok_and(|metadata| sources.contains(&VideoId::of(&metadata)))
    };
    let originals = others.into_iter().filter(was_cut);
    originals.map(|clip| clip.path.clone()).collect()
}

fn is_hidden(entry: &DirEntry) -> bool {
    const FILE_ATTRIBUTE_HIDDEN: u32 = 2;
    entry
        .metadata()
        .is_ok_and(|metadata| metadata.file_attributes() & FILE_ATTRIBUTE_HIDDEN != 0)
}

/// Whether a folder without clips may be one for clips. Others belong to the
/// user, who may keep clips next to something else.
fn has_nothing_else(folder: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return false;
    };
    entries.flatten().all(|entry| {
        let path = entry.path();
        let is_ours = path.extension().is_some_and(|extension| {
            // The editor saves pictures next to the clips.
            extension.eq_ignore_ascii_case("mp4") || extension.eq_ignore_ascii_case("png")
        });
        is_ours || is_hidden(&entry)
    })
}

/// Whether nothing would be lost with a folder. Windows hides its own notes.
pub fn is_empty(folder: &Path) -> bool {
    std::fs::read_dir(folder).is_ok_and(|entries| entries.flatten().all(|entry| is_hidden(&entry)))
}

pub fn is_video(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("mp4"))
}

fn in_folder(folder: &Path) -> Vec<ClipFile> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let folder_name = folder.file_name().unwrap_or_default().to_string_lossy();
    let old_kind = old_kind(folder);
    entries
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let path = entry.path();
            if !is_video(&path) || is_being_written(&path) {
                return None;
            }
            let metadata = entry.metadata().ok()?;
            let name = path.file_stem()?.to_string_lossy();
            let (title, kind) = read_name(&name);
            // The old folders were shared, so only the name tells the game.
            let game = match old_kind {
                Some(_) => title.unwrap_or(NO_GAME),
                None => &folder_name,
            };
            Some(ClipFile {
                kind: kind.or(old_kind).unwrap_or(ClipKind::Unknown),
                game: game.to_owned(),
                title: title.unwrap_or(&name).to_owned(),
                modified: metadata.modified().ok()?,
                size: metadata.len(),
                path: path.clone(),
            })
        })
        .collect()
}

/// Opening a file without letting others write fails while someone does.
fn is_being_written(path: &Path) -> bool {
    const FILE_SHARE_READ: u32 = 1;
    const ERROR_SHARING_VIOLATION: i32 = 32;
    OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(path)
        .is_err_and(|error| error.raw_os_error() == Some(ERROR_SHARING_VIOLATION))
}

/// The game in the name of a file that is not in the list of clips yet.
pub fn game_in_name(path: &Path) -> Option<String> {
    let name = path.file_stem()?.to_string_lossy();
    read_name(&name).0.map(str::to_owned)
}

/// Reads `Game 2026-12-22 21.15.04 Replay (2)`. The kind and the number may be
/// missing. Without a date, the user chose the name.
fn read_name(name: &str) -> (Option<&str>, Option<ClipKind>) {
    let is_number = |text: &str, separator: char, parts: usize| {
        text.split(separator).count() == parts
            && text.chars().all(|c| c.is_ascii_digit() || c == separator)
    };
    let mut rest = name;
    if let Some((start, number)) = name.rsplit_once(" (")
        && let Some(number) = number.strip_suffix(')')
        && is_number(number, ' ', 1)
    {
        rest = start;
    }
    let kind = KINDS
        .iter()
        .find_map(|&(word, kind)| Some((rest.strip_suffix(word)?.strip_suffix(' ')?, kind)));
    if let Some((start, _)) = kind {
        rest = start;
    }
    let mut parts = rest.rsplitn(3, ' ');
    match (parts.next(), parts.next(), parts.next()) {
        (Some(time), Some(date), Some(title))
            if is_number(time, '.', 3) && is_number(date, '-', 3) =>
        {
            (Some(title), kind.map(|(_, kind)| kind))
        }
        _ => (None, None),
    }
}

#[cfg(test)]
mod tests {
    use shadowcut_platform::set_sources;

    use super::*;

    fn all_in(folder: &Path) -> Found {
        find(folder, || true).unwrap().unwrap()
    }

    #[test]
    fn tells_an_empty_folder_from_one_that_cannot_be_read() {
        let folder = std::env::temp_dir().join(format!("shadowcut-missing-{}", std::process::id()));
        let clips = folder.join("Clips");
        assert!(find(&clips, || true).is_err());
        std::fs::create_dir(&folder).unwrap();
        // Nothing was recorded yet.
        assert!(all_in(&clips).folders.is_empty());
        std::fs::create_dir_all(clips.join("Doom")).unwrap();
        assert_eq!(all_in(&clips).folders, [clips.join("Doom")]);
        // Another search has started.
        assert!(find(&clips, || false).unwrap().is_none());
        std::fs::remove_dir_all(&clips).unwrap();
        std::fs::write(&clips, "not a folder").unwrap();
        assert!(find(&clips, || true).is_err());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn reads_the_names_of_files() {
        let game = Some("Elden Ring");
        assert_eq!(read_name("Elden Ring 2026-12-22 21.15.04"), (game, None));
        assert_eq!(
            read_name("Elden Ring 2026-12-22 21.15.04 Replay"),
            (game, Some(ClipKind::Replay))
        );
        assert_eq!(
            read_name("Elden Ring 2026-12-22 21.15.04 Clip (2)"),
            (game, Some(ClipKind::Edited))
        );
        assert_eq!(read_name("My best Clip"), (None, None));
        assert_eq!(read_name("holiday"), (None, None));
    }

    #[test]
    fn renaming_keeps_the_game_the_date_and_the_kind() {
        let renamed = |path: &str, kind, game: &str, title: &str| {
            let file = ClipFile {
                path: PathBuf::from(path),
                kind,
                game: game.to_owned(),
                title: String::new(),
                modified: SystemTime::UNIX_EPOCH,
                size: 0,
            };
            let path = file.renamed(title)?;
            Some(path.to_string_lossy().into_owned())
        };
        let replay = r"V\Portal\Portal 2026-12-22 21.15.04 Replay (2).mp4";
        assert_eq!(
            renamed(replay, ClipKind::Replay, "Portal", " The cake? ").unwrap(),
            r"V\Portal\The cake 2026-12-22 21.15.04 Replay (2).mp4"
        );
        assert_eq!(renamed(replay, ClipKind::Replay, "Portal", "?"), None);
        assert_eq!(
            renamed(r"V\Portal\holiday.MP4", ClipKind::Unknown, "Portal", "Lie").unwrap(),
            r"V\Portal\Lie.MP4"
        );
        // Older clips leave the folder that all games shared.
        let old = r"V\Replays\Doom 2026-12-22 21.15.04 (2).mp4";
        assert_eq!(
            renamed(old, ClipKind::Replay, "Doom", "Rip").unwrap(),
            r"V\Doom\Rip 2026-12-22 21.15.04 Replay (2).mp4"
        );
        assert_eq!(
            renamed(r"V\Replays\old.mp4", ClipKind::Replay, NO_GAME, "new").unwrap(),
            r"V\Replays\new.mp4"
        );
    }

    #[test]
    fn moving_keeps_the_name_and_the_kind() {
        let moved = |path: &str, kind| {
            let file = ClipFile {
                path: PathBuf::from(path),
                kind,
                game: "Doom".to_owned(),
                title: String::new(),
                modified: SystemTime::UNIX_EPOCH,
                size: 0,
            };
            let folder = file.own_folder().unwrap();
            let path = file.moved_to(Path::new(r"V\Best"));
            (
                path.to_string_lossy().into_owned(),
                folder.to_string_lossy().into_owned(),
            )
        };
        let own_folder = r"V\Doom".to_owned();
        assert_eq!(
            moved(
                r"V\Doom\Doom 2026-12-22 21.15.04 Replay.mp4",
                ClipKind::Replay
            ),
            (
                r"V\Best\Doom 2026-12-22 21.15.04 Replay.mp4".to_owned(),
                own_folder.clone()
            )
        );
        assert_eq!(
            moved(
                r"V\Recordings\Doom 2026-12-22 21.15.04 (2).mp4",
                ClipKind::Recording
            ),
            (
                r"V\Best\Doom 2026-12-22 21.15.04 Recording (2).mp4".to_owned(),
                own_folder.clone()
            )
        );
        assert_eq!(
            moved(r"V\Doom\Rip (and tear).mp4", ClipKind::Unknown),
            (r"V\Best\Rip (and tear).mp4".to_owned(), own_folder)
        );
    }

    #[test]
    fn lists_folders_that_are_empty_or_have_clips() {
        let folder = std::env::temp_dir().join(format!("shadowcut-folders-{}", std::process::id()));
        for name in ["Best", "Doom", "Notes", "Mixed", "Clips", "Pictures"] {
            std::fs::create_dir_all(folder.join(name)).unwrap();
        }
        for name in [
            r"Doom\1.mp4",
            r"Notes\plan.txt",
            r"Mixed\1.mp4",
            r"Mixed\plan.txt",
            r"Pictures\1.png",
        ] {
            std::fs::write(folder.join(name), name).unwrap();
        }
        let mut names: Vec<_> = all_in(&folder)
            .folders
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, ["Best", "Doom", "Mixed", "Pictures"]);
        assert!(is_empty(&folder.join("Best")) && !is_empty(&folder.join("Pictures")));
        assert!(is_reserved(&folder.join("clips")) && !is_reserved(&folder.join("Best")));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn knows_which_clips_were_cut() {
        let folder =
            std::env::temp_dir().join(format!("shadowcut-originals-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("Doom")).unwrap();
        let path = |name: &str| folder.join("Doom").join(name);
        let replay = path("Doom 2026-12-22 21.15.04 Replay.mp4");
        let other = path("Doom 2026-12-22 21.16.04 Replay.mp4");
        let cut = path("Doom 2026-12-22 21.17.04 Clip.mp4");
        let second = path("Doom 2026-12-22 21.18.04 Clip.mp4");
        for (file, content) in [
            (&replay, "a"),
            (&other, "bb"),
            (&cut, "ccc"),
            (&second, "d"),
        ] {
            std::fs::write(file, content).unwrap();
        }
        set_sources(&cut, std::slice::from_ref(&replay)).unwrap();
        // A cut clip that was cut again is not an original.
        set_sources(&second, std::slice::from_ref(&cut)).unwrap();
        assert_eq!(all_in(&folder).originals, HashSet::from([replay]));
        std::fs::remove_file(&cut).unwrap();
        assert!(all_in(&folder).originals.is_empty());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn lists_finished_clips_newest_first() {
        let folder = std::env::temp_dir().join(format!("shadowcut-clips-{}", std::process::id()));
        for name in [OLD_RECORDINGS_FOLDER, OLD_REPLAYS_FOLDER, "Portal"] {
            std::fs::create_dir_all(folder.join(name)).unwrap();
        }
        let now = SystemTime::now();
        let write = |name: &str, age: u64| {
            let path = folder.join(name);
            std::fs::write(&path, name).unwrap();
            let file = OpenOptions::new().write(true).open(path).unwrap();
            file.set_modified(now - std::time::Duration::from_secs(age))
                .unwrap();
        };
        write(r"Recordings\Doom 2026-12-22 21.15.04.mp4", 60);
        write(r"Replays\old.MP4", 50);
        write(r"Portal\Portal 2026-12-22 21.15.04 Replay.mp4", 40);
        write(r"Portal\The cake.mp4", 30);
        write(r"Portal\notes.txt", 20);
        let running = std::fs::File::create(folder.join(r"Portal\now.mp4"));

        let clips = all_in(&folder).clips;
        let found: Vec<_> = clips
            .iter()
            .map(|clip| (clip.game.as_str(), clip.title.as_str(), clip.kind))
            .collect();
        assert_eq!(
            found,
            [
                ("Portal", "The cake", ClipKind::Unknown),
                ("Portal", "Portal", ClipKind::Replay),
                (NO_GAME, "old", ClipKind::Replay),
                ("Doom", "Doom", ClipKind::Recording),
            ]
        );
        drop(running);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
