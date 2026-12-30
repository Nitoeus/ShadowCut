//! How clips and games are called in the window.

use std::time::{Duration, SystemTime};

use shadowcut_i18n::Texts;

use crate::clip_files::{ClipFile, ClipKind, DESKTOP, NO_GAME};
use crate::clip_library::{Game, game_key};
use crate::shell::{self, Day};
use crate::ui::ClipSign;

const ONE_DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// Such as `Replay · Today 21:38 · 150 MB`.
pub fn details(file: &ClipFile, texts: &Texts) -> String {
    format!("{} · {}", origin(file, texts), texts.size(file.size))
}

/// The same for a clip whose day is known, such as `Replay · 21:38 · 150 MB`.
pub fn details_of_day(file: &ClipFile, texts: &Texts) -> String {
    let origin = joined(file, shell::local_hour(file.modified), texts);
    format!("{origin} · {}", texts.size(file.size))
}

/// How and when a clip was made, such as `Replay · Today 21:38`.
pub fn origin(file: &ClipFile, texts: &Texts) -> String {
    joined(file, day_and_hour(file.modified, texts), texts)
}

fn joined(file: &ClipFile, when: Option<String>, texts: &Texts) -> String {
    let kind = texts.get(kind_key(file.kind));
    match when {
        Some(when) => format!("{kind} · {when}"),
        None => kind,
    }
}

/// What tells a clip apart from others of its game in little room: its own name,
/// or else when it was made, such as `Today 21:38` or `28 Dec 21:38`.
pub fn row_title(file: &ClipFile, texts: &Texts) -> String {
    if is_named(file) {
        return file.title.clone();
    }
    let made = || {
        let day = shell::day(file.modified)?;
        let day =
            recent_day(day, texts).or_else(|| shell::short_day(file.modified, texts.language()))?;
        Some(format!("{day} {}", shell::local_hour(file.modified)?))
    };
    made().unwrap_or_else(|| texts.get(kind_key(file.kind)))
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

/// What the window may show of a clip and its file does not tell: the title of
/// its game, and in every form when it was made. The search looks here as well.
pub fn searched(file: &ClipFile, games: &[Game], texts: &Texts) -> String {
    let parts = [
        Some(game_title(game_name(file, games), texts)),
        shell::local_time(file.modified),
        shell::local_date(file.modified, texts.language()),
        shell::short_day(file.modified, texts.language()),
        shell::day(file.modified).map(|day| day_name(day, file, texts)),
    ];
    parts.into_iter().flatten().collect::<Vec<_>>().join(" ")
}

/// The name that the user gave the file, or else that of its game.
pub fn clip_title(file: &ClipFile, games: &[Game], texts: &Texts) -> String {
    if is_named(file) {
        file.title.clone()
    } else {
        game_title(game_name(file, games), texts)
    }
}

/// Such as `Yesterday` or `Monday, December 28`.
pub fn day_name(day: Day, file: &ClipFile, texts: &Texts) -> String {
    let this_year = shell::day(SystemTime::now()).is_some_and(|(year, ..)| year == day.0);
    let without_year = || {
        let (weekday, day) =
            shell::weekday_and_day(file.modified, texts.language()).filter(|_| this_year)?;
        let names = [("weekday", weekday.as_str()), ("day", day.as_str())];
        Some(texts.with_all("clips.day", &names))
    };
    recent_day(day, texts)
        .or_else(without_year)
        .or_else(|| shell::local_date(file.modified, texts.language()))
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

    fn clip(title: &str, modified: SystemTime) -> ClipFile {
        ClipFile {
            path: "clip.mp4".into(),
            game: "Portal".to_owned(),
            title: title.to_owned(),
            kind: ClipKind::Replay,
            modified,
            size: 1_000_000,
        }
    }

    #[test]
    fn cards_tell_clips_apart() {
        let texts = Texts::new(shadowcut_i18n::Language::Turkish);
        let now = SystemTime::now();
        let hour = shell::local_hour(now).unwrap();
        let plain = clip("Portal", now);
        assert_eq!(clip_title(&plain, &[], &texts), "Portal");
        let details = details_of_day(&plain, &texts);
        assert_eq!(details, format!("Tekrar · {hour} · 1 MB"));
        assert_eq!(origin(&plain, &texts), format!("Tekrar · Bugün {hour}"));

        let named = clip("The cake", now);
        assert_eq!(clip_title(&named, &[], &texts), "The cake");
    }

    #[test]
    fn rows_have_a_name_or_a_time() {
        let texts = Texts::new(shadowcut_i18n::Language::Turkish);
        let now = SystemTime::now();
        assert_eq!(row_title(&clip("The cake", now), &texts), "The cake");
        assert!(row_title(&clip("Portal", now), &texts).starts_with("Bugün "));
        let old = now - 400 * ONE_DAY;
        let title = row_title(&clip("Portal", old), &texts);
        assert!(title.ends_with(&shell::local_hour(old).unwrap()));
    }

    #[test]
    fn only_other_years_are_named() {
        let texts = Texts::new(shadowcut_i18n::Language::English);
        let name = |time| day_name(shell::day(time).unwrap(), &clip("", time), &texts);
        let now = SystemTime::now();
        assert_eq!(name(now), "Today");
        let old = now - 400 * ONE_DAY;
        assert_eq!(name(old), shell::local_date(old, texts.language()).unwrap());
        let (year, month, _) = shell::day(now).unwrap();
        // Half a year ago may be the last one.
        if month > 6 {
            let name = name(now - 100 * ONE_DAY);
            assert!(!name.contains(&year.to_string()) && name.contains(", "));
        }
    }

    #[test]
    fn every_time_that_is_shown_can_be_searched() {
        for language in shadowcut_i18n::Language::ALL {
            let texts = Texts::new(language);
            for age in [0, 1, 10, 400] {
                let clip = clip("Portal", SystemTime::now() - age * ONE_DAY);
                let day = shell::day(clip.modified).unwrap();
                let shown = [
                    clip_title(&clip, &[], &texts),
                    row_title(&clip, &texts),
                    day_and_hour(clip.modified, &texts).unwrap(),
                    day_name(day, &clip, &texts),
                ];
                let searched = searched(&clip, &[], &texts);
                for word in shown.iter().flat_map(|text| text.split_whitespace()) {
                    assert!(searched.contains(word), "{word} is not in {searched}");
                }
            }
        }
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
