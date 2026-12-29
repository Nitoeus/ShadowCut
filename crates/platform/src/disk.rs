use std::path::Path;

use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::core::HSTRING;

/// How many bytes the user can still write to the drive of a folder. The folder
/// itself may not exist yet.
pub fn free_space(folder: &Path) -> Option<u64> {
    let existing = folder.ancestors().find(|folder| folder.is_dir())?;
    let mut free = 0;
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(existing), Some(&mut free), None, None) }.ok()?;
    Some(free)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_the_drive_of_a_new_folder() {
        let folder = std::env::temp_dir().join("no such folder").join("inside");
        assert!(free_space(&folder).is_some_and(|free| free > 0));
        assert_eq!(free_space(Path::new("")), None);
    }
}
