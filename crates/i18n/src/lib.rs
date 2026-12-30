//! Translated texts. The translations live in `locales/` at the project root.

use std::collections::HashMap;

use windows::Win32::Globalization::GetUserDefaultUILanguage;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    English,
    Turkish,
}

impl Language {
    pub const ALL: [Self; 2] = [Self::English, Self::Turkish];

    /// The user's choice, or else the language of Windows if it is supported.
    pub fn choose(setting: Option<&str>) -> Self {
        setting
            .and_then(Self::from_code)
            .unwrap_or_else(Self::system)
    }

    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|language| language.code() == code)
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Turkish => "tr",
        }
    }

    /// The name in the language itself.
    pub fn name(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::Turkish => "Türkçe",
        }
    }

    fn system() -> Self {
        /// The lower ten bits of a language number, without the region.
        const PRIMARY_LANGUAGE: u16 = 0x3FF;
        const TURKISH: u16 = 0x1F;
        match unsafe { GetUserDefaultUILanguage() } & PRIMARY_LANGUAGE {
            TURKISH => Self::Turkish,
            _ => Self::English,
        }
    }

    fn source(self) -> &'static str {
        match self {
            Self::English => include_str!("../../../locales/en.json"),
            Self::Turkish => include_str!("../../../locales/tr.json"),
        }
    }
}

/// All texts of one language.
#[derive(Clone, Debug)]
pub struct Texts {
    language: Language,
    texts: HashMap<String, String>,
}

impl Texts {
    pub fn new(language: Language) -> Self {
        Self {
            language,
            texts: serde_json::from_str(language.source())
                .expect("the tests check the translation files"),
        }
    }

    pub fn language(&self) -> Language {
        self.language
    }

    /// Returns the key itself if there is no such text, so mistakes are visible.
    pub fn get(&self, key: &str) -> String {
        self.texts
            .get(key)
            .cloned()
            .unwrap_or_else(|| key.to_owned())
    }

    /// Like [`get`](Self::get), and replaces `{name}` with `value`.
    pub fn with(&self, key: &str, name: &str, value: &str) -> String {
        self.with_all(key, &[(name, value)])
    }

    /// The same for several names.
    pub fn with_all(&self, key: &str, values: &[(&str, &str)]) -> String {
        let fill = |text: String, (name, value): &(&str, &str)| {
            text.replace(&format!("{{{name}}}"), value)
        };
        values.iter().fold(self.get(key), fill)
    }

    /// Describes the size of a file, such as `1.5 GB`.
    pub fn size(&self, bytes: u64) -> String {
        const MEGABYTE: f64 = 1024.0 * 1024.0;
        const GIGABYTE: f64 = 1024.0 * MEGABYTE;
        let bytes = bytes as f64;
        if bytes < GIGABYTE {
            // Only nothing at all needs no space.
            let least = f64::from(u8::from(bytes > 0.0));
            return format!("{:.0} MB", (bytes / MEGABYTE).max(least));
        }
        if bytes >= 100.0 * GIGABYTE {
            return format!("{:.0} GB", bytes / GIGABYTE);
        }
        let size = format!("{:.1} GB", bytes / GIGABYTE);
        match self.language {
            Language::English => size,
            Language::Turkish => size.replace('.', ","),
        }
    }

    /// Describes a length of time, such as `2 minutes`.
    pub fn duration(&self, seconds: u32) -> String {
        match seconds {
            60 => self.get("unit.minute"),
            _ if seconds.is_multiple_of(60) => {
                self.with("unit.minutes", "count", &(seconds / 60).to_string())
            }
            _ => self.with("unit.seconds", "count", &seconds.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::Path;

    use super::*;

    fn placeholders(text: &str) -> BTreeSet<&str> {
        text.split('{')
            .skip(1)
            .filter_map(|rest| rest.split_once('}'))
            .map(|(name, _)| name)
            .collect()
    }

    #[test]
    fn all_languages_have_the_same_texts() {
        let english = Texts::new(Language::English).texts;
        for language in Language::ALL {
            let texts = Texts::new(language).texts;
            assert_eq!(
                texts.keys().collect::<BTreeSet<_>>(),
                english.keys().collect::<BTreeSet<_>>()
            );
            for (key, text) in &texts {
                assert!(!text.is_empty(), "{key} is empty");
                assert_eq!(placeholders(text), placeholders(&english[key]), "{key}");
            }
        }
    }

    #[test]
    fn prefers_the_users_choice() {
        assert_eq!(Language::choose(Some("tr")), Language::Turkish);
        assert_eq!(Language::choose(Some("en")), Language::English);
        assert_eq!(Language::from_code("xx"), None);
    }

    #[test]
    fn describes_lengths_of_time() {
        let texts = Texts::new(Language::English);
        assert_eq!(texts.duration(30), "30 seconds");
        assert_eq!(texts.duration(60), "1 minute");
        assert_eq!(texts.duration(300), "5 minutes");
    }

    #[test]
    fn describes_sizes_of_files() {
        let texts = Texts::new(Language::Turkish);
        assert_eq!(texts.size(0), "0 MB");
        assert_eq!(texts.size(10), "1 MB");
        assert_eq!(texts.size(300 << 20), "300 MB");
        assert_eq!(texts.size(1536 << 20), "1,5 GB");
        assert_eq!(texts.size(412 << 30), "412 GB");
    }

    #[test]
    fn fills_several_places_of_a_text() {
        let texts = Texts::new(Language::Turkish);
        let day = texts.with_all(
            "clips.day",
            &[("weekday", "Pazartesi"), ("day", "28 Aralık")],
        );
        assert_eq!(day, "28 Aralık Pazartesi");
    }

    /// Reads all quoted words of the program that look like a text key.
    fn used_keys(folder: &Path, keys: &mut BTreeSet<String>) {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                used_keys(&path, keys);
            } else if path.extension().is_some_and(|e| e == "rs" || e == "slint") {
                let source = std::fs::read_to_string(&path).unwrap();
                keys.extend(source.split('"').map(str::to_owned));
            }
        }
    }

    #[test]
    fn the_program_uses_exactly_these_texts() {
        let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let mut quoted = BTreeSet::new();
        for name in [
            "app/src",
            "app/ui",
            "i18n/src",
            "protocol/src",
            "service/src",
        ] {
            used_keys(&crates.join(name), &mut quoted);
        }
        let texts = Texts::new(Language::English).texts;
        for key in texts.keys() {
            assert!(quoted.contains(key), "{key} is never used");
        }
        let groups: BTreeSet<_> = texts.keys().filter_map(|key| key.split_once('.')).collect();
        let groups: BTreeSet<_> = groups.into_iter().map(|(group, _)| group).collect();
        for word in &quoted {
            let is_key = word.split_once('.').is_some_and(|(group, name)| {
                groups.contains(group)
                    && !name.is_empty()
                    && name
                        .chars()
                        .all(|c| c.is_ascii_lowercase() || c == '_' || c.is_ascii_digit())
            });
            let is_file = [".slint", ".json", ".rs", ".svg"]
                .iter()
                .any(|end| word.ends_with(end));
            assert!(
                !is_key || is_file || texts.contains_key(word),
                "{word} is missing"
            );
        }
    }

    #[test]
    fn shows_missing_texts_as_their_key() {
        assert_eq!(Texts::new(Language::English).get("no.text"), "no.text");
    }
}
