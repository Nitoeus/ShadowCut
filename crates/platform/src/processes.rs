use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::core::{Owned, PWSTR};

/// Returns a process's program name without its extension, such as `Discord`,
/// or `None` when the process has already exited.
pub fn process_name(process_id: u32) -> Option<String> {
    let path = process_path(process_id)?;
    Some(path.file_stem()?.to_string_lossy().into_owned())
}

/// Returns where the program of a process is.
pub fn process_path(process_id: u32) -> Option<PathBuf> {
    const LONGEST_PATH: usize = 1024;
    let process =
        unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process_id) }.ok()?;
    let mut path = [0u16; LONGEST_PATH];
    let mut length = LONGEST_PATH as u32;
    let result = unsafe {
        QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(path.as_mut_ptr()),
            &mut length,
        )
    };
    let _ = unsafe { CloseHandle(process) };
    result.ok()?;
    Some(String::from_utf16_lossy(&path[..length as usize]).into())
}

/// Maps every running process to the process that started it.
pub fn parent_processes() -> HashMap<u32, u32> {
    let mut parents = HashMap::new();
    for_each_process(|entry| {
        parents.insert(entry.th32ProcessID, entry.th32ParentProcessID);
    });
    parents
}

/// Returns where a running program is. `name` has no extension, and large and
/// small letters are the same.
pub fn find_program(name: &str) -> Option<PathBuf> {
    let name = name.to_lowercase();
    let mut processes = Vec::new();
    for_each_process(|entry| {
        let length = entry.szExeFile.iter().position(|&unit| unit == 0);
        let file = String::from_utf16_lossy(&entry.szExeFile[..length.unwrap_or(0)]);
        let file = PathBuf::from(file.to_lowercase());
        if file.file_stem().is_some_and(|stem| *stem == *name) {
            processes.push(entry.th32ProcessID);
        }
    });
    // Windows does not tell the path of protected processes.
    processes.into_iter().find_map(process_path)
}

/// The lowercase names of all running programs, without their extension.
pub fn running_programs() -> HashSet<String> {
    let mut names = HashSet::new();
    for_each_process(|entry| {
        let length = entry.szExeFile.iter().position(|&unit| unit == 0);
        let file = String::from_utf16_lossy(&entry.szExeFile[..length.unwrap_or(0)]);
        if let Some(name) = PathBuf::from(file.to_lowercase()).file_stem() {
            names.insert(name.to_string_lossy().into_owned());
        }
    });
    names
}

fn for_each_process(mut action: impl FnMut(&PROCESSENTRY32W)) {
    let Ok(snapshot) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
        return;
    };
    // SAFETY: the new handle has no other owner.
    let snapshot: Owned<HANDLE> = unsafe { Owned::new(snapshot) };
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut found = unsafe { Process32FirstW(*snapshot, &mut entry) };
    while found.is_ok() {
        action(&entry);
        found = unsafe { Process32NextW(*snapshot, &mut entry) };
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_this_process_and_its_parent() {
        let own = std::process::id();
        assert!(process_name(own).unwrap().starts_with("shadowcut_platform"));
        assert!(parent_processes().contains_key(&own));
    }

    #[test]
    fn finds_a_program_by_its_name() {
        let own = std::env::current_exe().unwrap();
        let name = own.file_stem().unwrap().to_string_lossy().to_uppercase();
        let found = find_program(&name).unwrap();
        assert_eq!(found.file_name(), own.file_name());
        assert_eq!(find_program("no such program"), None);
        assert!(running_programs().contains(&name.to_lowercase()));
    }
}
