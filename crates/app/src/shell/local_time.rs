use std::time::{Duration, SystemTime};

use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::Globalization::{
    DATE_LONGDATE, DATE_SHORTDATE, ENUM_DATE_FORMATS_FLAGS, GetDateFormatEx, GetTimeFormatEx,
    TIME_NOSECONDS,
};
use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};

/// A date in the time zone of the user: year, month and day.
pub type Day = (u16, u16, u16);

pub fn day(time: SystemTime) -> Option<Day> {
    let local = to_local(time)?;
    Some((local.wYear, local.wMonth, local.wDay))
}

/// Formats a time the way the user chose in the settings of Windows.
pub fn local_time(time: SystemTime) -> Option<String> {
    date_and_hour(&to_local(time)?)
}

/// The same for numbers that are already in the time zone of the user.
pub fn local_moment((year, month, day): Day, (hour, minute): (u16, u16)) -> Option<String> {
    date_and_hour(&SYSTEMTIME {
        wYear: year,
        wMonth: month,
        wDay: day,
        wHour: hour,
        wMinute: minute,
        ..Default::default()
    })
}

fn date_and_hour(local: &SYSTEMTIME) -> Option<String> {
    let date = format_date(local, DATE_SHORTDATE)?;
    Some(format!("{date} {}", format_hour(local)?))
}

/// Only the date, with the name of the month.
pub fn local_date(time: SystemTime) -> Option<String> {
    format_date(&to_local(time)?, DATE_LONGDATE)
}

/// Only the hour and minute.
pub fn local_hour(time: SystemTime) -> Option<String> {
    format_hour(&to_local(time)?)
}

fn format_hour(local: &SYSTEMTIME) -> Option<String> {
    let mut hour = [0; 64];
    let length =
        unsafe { GetTimeFormatEx(None, TIME_NOSECONDS, Some(local), None, Some(&mut hour)) };
    text(&hour, length)
}

fn format_date(local: &SYSTEMTIME, style: ENUM_DATE_FORMATS_FLAGS) -> Option<String> {
    let mut date = [0; 128];
    let length = unsafe { GetDateFormatEx(None, style, Some(local), None, Some(&mut date), None) };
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
        assert!(local_date(time).unwrap().contains("2026"));
        assert!(
            local_time(time)
                .unwrap()
                .contains(&local_hour(time).unwrap())
        );
        assert_eq!(day(time), Some((2026, 12, local.wDay)));
        let moment = local_moment((2026, 12, local.wDay), (local.wHour, local.wMinute));
        assert_eq!(moment, local_time(time));
        // Windows refuses dates that do not exist.
        assert_eq!(local_moment((2026, 13, 1), (0, 0)), None);
    }
}
