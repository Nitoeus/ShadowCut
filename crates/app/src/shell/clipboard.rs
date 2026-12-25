use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::UI::Shell::DROPFILES;

use crate::single_instance;

/// How Windows calls a list of files (`CF_HDROP`).
const FILES: u32 = 15;
/// Other programs keep the clipboard only for a moment.
const TRIES: u32 = 10;
const PAUSE: Duration = Duration::from_millis(20);

/// Closes the clipboard for this program when dropped.
struct Clipboard;

impl Clipboard {
    fn open() -> Result<Self> {
        let mut tries = 1;
        loop {
            // Without a window, Windows may refuse the new content.
            match unsafe { OpenClipboard(single_instance::window()) } {
                Ok(()) => return Ok(Self),
                Err(error) if tries == TRIES => {
                    return Err(error).context("another program uses the clipboard");
                }
                Err(_) => tries += 1,
            }
            std::thread::sleep(PAUSE);
        }
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        // Fails only if it is not open.
        let _ = unsafe { CloseClipboard() };
    }
}

/// Copies files like Explorer does, so they can be pasted into a folder or chat.
pub fn copy_files(paths: &[PathBuf]) -> Result<()> {
    let list = file_list(paths);
    let _clipboard = Clipboard::open()?;
    unsafe {
        EmptyClipboard()?;
        let memory = global_memory(&list)?;
        if let Err(error) = SetClipboardData(FILES, Some(HANDLE(memory.0))) {
            // The memory only belongs to Windows after success.
            let _ = GlobalFree(Some(memory));
            return Err(error.into());
        }
    }
    Ok(())
}

/// A header, followed by the paths with a zero after each, and one more.
fn file_list(paths: &[PathBuf]) -> Vec<u8> {
    let mut list = Vec::new();
    // Where the path starts.
    list.extend((size_of::<DROPFILES>() as u32).to_le_bytes());
    // The place of the mouse, which only matters for dropped files.
    list.extend([0; size_of::<DROPFILES>() - 2 * size_of::<u32>()]);
    // The paths have two bytes per character.
    list.extend(1u32.to_le_bytes());
    for path in paths {
        let path = path.as_os_str().encode_wide();
        list.extend(path.chain([0]).flat_map(u16::to_le_bytes));
    }
    list.extend([0, 0]);
    list
}

unsafe fn global_memory(content: &[u8]) -> Result<HGLOBAL> {
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, content.len())?;
        let target = GlobalLock(memory);
        if target.is_null() {
            let _ = GlobalFree(Some(memory));
            bail!("no memory for the clipboard");
        }
        std::ptr::copy_nonoverlapping(content.as_ptr(), target.cast(), content.len());
        // Also reports an error when the memory is simply no longer locked.
        let _ = GlobalUnlock(memory);
        Ok(memory)
    }
}

#[cfg(test)]
mod tests {
    use windows::Win32::System::DataExchange::GetClipboardData;
    use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};

    use super::*;

    #[test]
    #[ignore = "replaces what the user copied"]
    fn copies_a_file() {
        let file = std::env::current_exe().unwrap();
        copy_files(std::slice::from_ref(&file)).unwrap();
        let _clipboard = Clipboard::open().unwrap();
        let mut path = [0; 1024];
        let length = unsafe {
            let files = GetClipboardData(FILES).unwrap();
            DragQueryFileW(HDROP(files.0), 0, Some(&mut path))
        };
        let copied = String::from_utf16_lossy(&path[..length as usize]);
        assert_eq!(copied, file.to_string_lossy());
    }

    #[test]
    fn lists_files_like_explorer() {
        let list = file_list(&["C:\\ü.mp4", "D:\\2.mp4"].map(PathBuf::from));
        assert_eq!(size_of::<DROPFILES>(), 20);
        assert_eq!(list[..4], 20u32.to_le_bytes());
        assert_eq!(list[4..16], [0; 12]);
        assert_eq!(list[16..20], 1u32.to_le_bytes());
        let (characters, _) = list[20..].as_chunks::<2>();
        let path: Vec<u16> = characters.iter().map(|c| u16::from_le_bytes(*c)).collect();
        assert_eq!(
            String::from_utf16(&path).unwrap(),
            "C:\\ü.mp4\0D:\\2.mp4\0\0"
        );
    }
}
