use std::time::{Duration, SystemTime};

use shadowcut_i18n::Language;
use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::Globalization::{
    DATE_LONGDATE, DATE_SHORTDATE, ENUM_DATE_FORMATS_FLAGS, GetDateFormatEx, GetLocaleInfoEx,
    GetTimeFormatEx, GetUserDefaultLocaleName, LOCALE_SMONTHDAY, TIME_NOSECONDS,
};
use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
use windows::core::{HSTRING, PCWSTR, w};

/// A date in the time zone of the user: year, month and day.
pub type Day = (u16, u16, u16);

pub fn day(time: SystemTime) -> Option<Day> {
    let local = to_local(time)?;
    Some((local.wYear, local.wMonth, local.wDay))
}

/// Formats a time the way the user chose in the settings of Windows.
pub fn local_time(time: SystemTime) -> Option<String> {
    let date = format_date(PCWSTR::null(), &to_local(time)?, DATE_SHORTDATE, None)?;
    Some(format!("{date} {}", local_hour(time)?))
}

/// Only the date, with the name of the month.
pub fn local_date(time: SystemTime, language: Language) -> Option<String> {
    let names = Names::of(language);
    format_date(names.locale(), &to_local(time)?, DATE_LONGDATE, None)
}

/// The name of the weekday, and the day with the name of its month.
pub fn weekday_and_day(time: SystemTime, language: Language) -> Option<(String, String)> {
    let names = Names::of(language);
    let locale = names.locale();
    // Whether the day or the month comes first.
    let mut pattern = [0; 80];
    let length = unsafe { GetLocaleInfoEx(locale, LOCALE_SMONTHDAY, Some(&mut pattern)) };
    let day = (length > 0).then(|| by_pattern(&names, time, PCWSTR(pattern.as_ptr())));
    Some((by_pattern(&names, time, w!("dddd"))?, day.flatten()?))
}

/// The day with a short name of its month, such as `28 Dec`.
pub fn short_day(time: SystemTime, language: Language) -> Option<String> {
    by_pattern(&Names::of(language), time, w!("d MMM"))
}

/// Where the names of days and months come from.
struct Names(Option<HSTRING>);

impl Names {
    /// The settings of Windows count if they are about the language of the
    /// window, so the region of the user stays.
    fn of(language: Language) -> Self {
        let mut name = [0; 85];
        let length = unsafe { GetUserDefaultLocaleName(&mut name) };
        let windows = text(&name, length).unwrap_or_default();
        let is_same = windows.split('-').next() == Some(language.code());
        Self((!is_same).then(|| HSTRING::from(language.code())))
    }

    fn locale(&self) -> PCWSTR {
        let name = self.0.as_ref();
        name.map_or(PCWSTR::null(), |name| PCWSTR(name.as_ptr()))
    }
}

fn by_pattern(names: &Names, time: SystemTime, pattern: PCWSTR) -> Option<String> {
    let style = ENUM_DATE_FORMATS_FLAGS(0);
    format_date(names.locale(), &to_local(time)?, style, Some(pattern))
}

/// Only the hour and minute.
pub fn local_hour(time: SystemTime) -> Option<String> {
    let local = to_local(time)?;
    let mut hour = [0; 64];
    let length =
        unsafe { GetTimeFormatEx(None, TIME_NOSECONDS, Some(&local), None, Some(&mut hour)) };
    text(&hour, length)
}

/// Follows a pattern, or else one of the usual styles.
fn format_date(
    locale: PCWSTR,
    local: &SYSTEMTIME,
    style: ENUM_DATE_FORMATS_FLAGS,
    pattern: Option<PCWSTR>,
) -> Option<String> {
    let mut date = [0; 128];
    let pattern = pattern.unwrap_or_default();
    let length =
        unsafe { GetDateFormatEx(locale, style, Some(local), pattern, Some(&mut date), None) };
    text(&date, length)
}

fn to_local(time: SystemTime) -> Option<SYSTEMTIME> {
    /// Windows counts from the year 1601.
    const EPOCH_OFFSET: Duration = Duration::from_secs(11_644_473_600);
    let since_1601 = time.duration_since(SystemTime::UNIX_EPOCH).ok()? + EPOCH_OFFSET;
    let ticks = since_1601.as_nanos() / 100;
    let file_time = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let (mut utc, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    unsafe {
        FileTimeToSystemTime(&file_time, &mut utc).ok()?;
        SystemTimeToTzSpecificLocalTime(None, &utc, &mut local).ok()?;
    }
    Some(local)
}

/// The length includes the final NUL. Zero means that formatting failed.
fn text(buffer: &[u16], length: i32) -> Option<String> {
    let length = usize::try_from(length).ok()?.checked_sub(1)?;
    Some(String::from_utf16_lossy(&buffer[..length]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_dates_correctly() {
        // 2026-12-22 12:00 UTC, which is the same day in most time zones.
        let time = SystemTime::UNIX_EPOCH + Duration::from_secs(1_797_940_800);
        let local = to_local(time).unwrap();
        assert_eq!((local.wYear, local.wMonth), (2026, 12));
        assert!((21..=23).contains(&local.wDay));
        assert!(local_time(time).unwrap().contains("22"));
        assert!(
            local_time(time)
                .unwrap()
                .contains(&local_hour(time).unwrap())
        );
        assert_eq!(day(time), Some((2026, 12, local.wDay)));
        let number = local.wDay.to_string();
        for language in Language::ALL {
            let (weekday, date) = weekday_and_day(time, language).unwrap();
            assert!(!weekday.is_empty() && date.contains(&number));
            assert!(!date.contains("2026"));
            assert!(local_date(time, language).unwrap().contains("2026"));
            assert!(short_day(time, language).unwrap().contains(&number));
        }
    }

    #[test]
    fn days_have_names_in_the_language_of_the_window() {
        let time = SystemTime::UNIX_EPOCH + Duration::from_secs(1_797_940_800);
        for (language, weekdays, month) in [
            (
                Language::English,
                ["Monday", "Tuesday", "Wednesday"],
                "December",
            ),
            (
                Language::Turkish,
                ["Pazartesi", "Salı", "Çarşamba"],
                "Aralık",
            ),
        ] {
            let (weekday, date) = weekday_and_day(time, language).unwrap();
            assert!(weekdays.contains(&weekday.as_str()), "{weekday}");
            assert!(date.contains(month), "{date}");
            assert!(local_date(time, language).unwrap().contains(month));
        }
    }
}
