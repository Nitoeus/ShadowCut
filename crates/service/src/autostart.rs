use shadowcut_platform::app_name;
use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RegDeleteKeyValueW, RegSetKeyValueW,
};
use windows::core::{HSTRING, PCWSTR, w};

const RUN_KEY: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");

/// Starts this program whenever the user signs in, or stops doing so.
pub fn set(enabled: bool) -> anyhow::Result<()> {
    let name = HSTRING::from(app_name());
    if !enabled {
        let result = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, &name) };
        if result != ERROR_FILE_NOT_FOUND {
            result.ok()?;
        }
        return Ok(());
    }
    let command = HSTRING::from(format!("\"{}\"", std::env::current_exe()?.display()));
    let size = (command.len() + 1) * size_of::<u16>();
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            RUN_KEY,
            &name,
            REG_SZ.0,
            Some(command.as_ptr().cast()),
            size as u32,
        )
    }
    .ok()?;
    Ok(())
}
