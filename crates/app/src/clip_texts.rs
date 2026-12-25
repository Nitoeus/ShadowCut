//! How clips and games are called in the window.

use std::time::{Duration, SystemTime};

use shadowcut_i18n::Texts;

use crate::clip_files::{ClipFile, ClipKind, DESKTOP, NO_GAME, moment_in_name};
use crate::clip_library::{Game, game_key};
use crate::shell::{self, Day};
use crate::ui::ClipSign;

const ONE_DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// Such as `Replay · Today 21:38 · 150 MB`.
pub fn details(file: &ClipFile, texts: &Texts) -> String {
    let mut parts = vec![texts.get(kind_key(file.kind))];
    parts.extend(day_and_hour(file.modified, texts));
    parts.push(texts.size(file.size));
    parts.join(" · ")
}
/// The second line of a card. The sign on its picture tells the kind, and the
/// title of [`card_title`] tells when it was made.
pub fn card_details(file: &ClipFile, below_day: bool, texts: &Texts) -> String {
    let size = texts.size(file.size);
    if !is_named(file) {
        return size;
    }
    let when = if below_day {
        shell::local_hour(file.modified)
    } else {
        day_and_hour(file.modified, texts)
    };
    when.map_or_else(|| size.clone(), |when| format!("{when} · {size}"))
}

/// When a clip was made, such as `Today 21:38`.
pub fn when(file: &ClipFile, texts: &Texts) -> String {
    day_and_hour(file.modified, texts).unwrap_or_default()
}

/// Such as `Today 21:38`, or with the date for older ones.
fn day_and_hour(time: SystemTime, texts: &Texts) -> Option<String> {
    match recent_day(shell::day(time)?, texts) {
        Some(day) => Some(format!("{day} {}", shell::local_hour(time)?)),
        None => shell::local_time(time),
    }
}

/// Whether the user gave the file a name, or moved it away from its game.
fn is_named(file: &ClipFile) -> bool {
    game_key(&file.title) != game_key(&file.game)
}

fn kind_key(kind: ClipKind) -> &'static str {
    match kind {
        ClipKind::Recording => "clips.recording",
        ClipKind::Replay => "clips.replay",
        ClipKind::Edited => "clips.edited",
        ClipKind::Unknown => "clips.video",
    }
}

/// How the window marks this kind.
pub fn sign(kind: ClipKind) -> ClipSign {
    match kind {
        ClipKind::Recording => ClipSign::Recording,
        ClipKind::Replay => ClipSign::Replay,
        ClipKind::Edited => ClipSign::Cut,
        ClipKind::Unknown => ClipSign::None,
    }
}

/// The text `one` for a single thing, and otherwise `many` with the number.
pub fn counted(one: &str, many: &str, count: usize, texts: &Texts) -> String {
    match count {
        1 => texts.get(one),
        _ => texts.with(many, "count", &count.to_string()),
    }
}

/// Such as `24 clips · 3.2 GB`.
pub fn summary(clips: usize, size: u64, texts: &Texts) -> String {
    if clips == 0 {
        return texts.get("clips.no_clips");
    }
    format!(
        "{} · {}",
        counted("clips.count_one", "clips.count", clips, texts),
        texts.size(size)
    )
}

pub fn game_title(title: &str, texts: &Texts) -> String {
    match title {
        DESKTOP => texts.get("clips.desktop"),
        NO_GAME => texts.get("clips.other"),
        title => title.to_owned(),
    }
}

pub fn game_name<'a>(file: &'a ClipFile, games: &'a [Game]) -> &'a str {
    let key = game_key(&file.game);
    let game = games.iter().find(|game| game.key == key);
    game.map_or(&file.game, |game| &game.title)
}

/// The name that the user gave the file, or else its game and the time that is
/// in the name of the file, such as `Portal 22.12.2026 21:15`.
pub fn card_title(file: &ClipFile, games: &[Game], texts: &Texts) -> String {
    if is_named(file) {
        return file.title.clone();
    }
    let game = game_title(game_name(file, games), texts);
    let name = file.path.file_stem().unwrap_or_default().to_string_lossy();
    let made = moment_in_name(&name)
        .and_then(|(day, hour)| shell::local_moment(day, hour))
        .or_else(|| shell::local_time(file.modified));
    made.map_or_else(|| game.clone(), |made| format!("{game} {made}"))
}

/// The name that the user gave the file, or else what it shows. Within a game,
/// its name would be the same on every line.
pub fn clip_title(file: &ClipFile, games: &[Game], in_game: bool, texts: &Texts) -> String {
    if is_named(file) {
        file.title.clone()
    } else if in_game {
        texts.get(kind_key(file.kind))
    } else {
        game_title(game_name(file, games), texts)
    }
}

pub fn day_name(day: Day, file: &ClipFile, texts: &Texts) -> String {
    recent_day(day, texts)
        .or_else(|| shell::local_date(file.modified))
        .unwrap_or_default()
}

/// The word for today or yesterday, and nothing for older days.
fn recent_day(day: Day, texts: &Texts) -> Option<String> {
    let now = SystemTime::now();
    if shell::day(now) == Some(day) {
        Some(texts.get("clips.today"))
    } else if shell::day(now - ONE_DAY) == Some(day) {
        Some(texts.get("clips.yesterday"))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_tell_clips_apart() {
        let texts = Texts::new(shadowcut_i18n::Language::Turkish);
        let clip = |title: &str, path: &str| ClipFile {
            path: path.into(),
            game: "Portal".to_owned(),
            title: title.to_owned(),
            kind: ClipKind::Replay,
            modified: SystemTime::now(),
            size: 1_000_000,
        };
        let made = shell::local_moment((2026, 12, 22), (21, 15)).unwrap();
        let plain = clip("Portal", "Portal 2026-12-22 21.15.04 Replay.mp4");
        assert_eq!(card_title(&plain, &[], &texts), format!("Portal {made}"));
        assert_eq!(card_details(&plain, true, &texts), texts.size(1_000_000));

        let named = clip("The cake", "The cake 2026-12-22 21.15.04 Replay.mp4");
        assert_eq!(card_title(&named, &[], &texts), "The cake");
        assert!(card_details(&named, false, &texts).starts_with("Bugün "));
    }

    #[test]
    fn only_recent_days_have_names() {
        let texts = Texts::new(shadowcut_i18n::Language::Turkish);
        let now = SystemTime::now();
        let text = |time| day_and_hour(time, &texts).unwrap();
        assert!(text(now).starts_with("Bugün "));
        assert!(text(now - ONE_DAY).starts_with("Dün "));
        let old = now - 10 * ONE_DAY;
        assert_eq!(text(old), shell::local_time(old).unwrap());
    }
}
