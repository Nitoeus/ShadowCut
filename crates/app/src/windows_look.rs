//! The colors that the user chose in the settings of Windows.

use windows::Win32::Foundation::{ERROR_SUCCESS, LPARAM};
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_ROUTINE_FLAGS, RRF_RT_REG_BINARY, RRF_RT_REG_DWORD, RegGetValueW,
};
use windows::core::{PCWSTR, w};

/// What Windows keeps for each of the shades of its color.
const BYTES_PER_COLOR: usize = 4;
/// Which shades it uses itself on dark and on light surfaces.
const ON_DARK: usize = 1;
const ON_LIGHT: usize = 4;
const CHOSEN: usize = 3;
/// The color that Windows comes with. The theme has its own shades of it.
const USUAL: u32 = 0x00_78_D4;

/// Whether programs should be dark. They are until Windows says otherwise.
pub fn is_dark() -> bool {
    let mut is_light = [0; 4];
    let found = read(
        w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
        w!("AppsUseLightTheme"),
        RRF_RT_REG_DWORD,
        &mut is_light,
    );
    !found || u32::from_le_bytes(is_light) == 0
}

/// The chosen color for dark and for light surfaces, unless it is the usual one.
pub fn accent() -> Option<[u32; 2]> {
    let mut shades = [0; 8 * BYTES_PER_COLOR];
    let found = read(
        w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Accent"),
        w!("AccentPalette"),
        RRF_RT_REG_BINARY,
        &mut shades,
    );
    found.then(|| shades_of(&shades)).flatten()
}

fn shades_of(shades: &[u8]) -> Option<[u32; 2]> {
    let (shades, _) = shades.as_chunks::<BYTES_PER_COLOR>();
    let shade = |place: usize| {
        let [red, green, blue, _] = *shades.get(place)?;
        Some(u32::from_be_bytes([0, red, green, blue]))
    };
    let is_usual = shade(CHOSEN)? == USUAL;
    (!is_usual).then_some([shade(ON_DARK)?, shade(ON_LIGHT)?])
}

/// Whether a message about changed settings is about these.
pub fn is_meant(lparam: LPARAM) -> bool {
    let name = PCWSTR(lparam.0 as *const u16);
    !name.is_null() && unsafe { name.to_string() }.is_ok_and(|name| name == "ImmersiveColorSet")
}

/// Fills the buffer, and returns whether there is such a value.
fn read(key: PCWSTR, name: PCWSTR, kind: REG_ROUTINE_FLAGS, buffer: &mut [u8]) -> bool {
    let mut size = buffer.len() as u32;
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key,
            name,
            kind,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    result == ERROR_SUCCESS && size as usize == buffer.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn palette(chosen: [u8; 3]) -> Vec<u8> {
        let mut shades = vec![0; 8 * BYTES_PER_COLOR];
        shades[4..7].copy_from_slice(&[0xFF, 0x80, 0x40]);
        shades[12..15].copy_from_slice(&chosen);
        shades[16..19].copy_from_slice(&[0x80, 0x20, 0x10]);
        shades
    }

    #[test]
    fn only_a_color_that_was_chosen_replaces_the_usual_one() {
        assert_eq!(
            shades_of(&palette([0xC0, 0x40, 0x20])),
            Some([0xFF_80_40, 0x80_20_10])
        );
        assert_eq!(shades_of(&palette([0x00, 0x78, 0xD4])), None);
        assert_eq!(shades_of(&[1, 2, 3]), None);
    }

    #[test]
    fn a_message_without_a_name_is_about_something_else() {
        assert!(!is_meant(LPARAM(0)));
        let name = w!("ImmersiveColorSet");
        assert!(is_meant(LPARAM(name.0 as isize)));
        let other = w!("Environment");
        assert!(!is_meant(LPARAM(other.0 as isize)));
    }
}
