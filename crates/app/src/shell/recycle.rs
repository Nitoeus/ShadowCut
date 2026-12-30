use std::path::{Path, PathBuf};

use anyhow::Result;
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::Win32::UI::Shell::{
    FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FOF_WANTNUKEWARNING,
    FileOperation, IFileOperation, IFileOperationProgressSink, IShellItem,
    SHCreateItemFromParsingName,
};
use windows::core::{HSTRING, Result as WindowsResult};

use super::recycle_report::{Report, Watcher};
use crate::single_instance;

/// Moves a file to the recycle bin and returns its place there, like
/// [`recycle_all`].
pub fn recycle(path: &Path) -> Result<Option<PathBuf>> {
    recycle_all(&[path.to_owned()]).remove(0)
}

/// Moves files to the recycle bin and returns the place of each there, in the
/// same order. A file that is gone for good has none, and neither has one that
/// the user kept: Windows asks about files that are too large for the bin, and
/// only once about all those on a drive without a bin.
pub fn recycle_all(paths: &[PathBuf]) -> Vec<Result<Option<PathBuf>>> {
    let (mut results, mut without_bin) = (Vec::new(), Vec::new());
    for (index, path) in paths.iter().enumerate() {
        // One operation for all would compare their whole size with the bin, and
        // could delete even the small ones for good.
        let report = delete(&[path], true).remove(0);
        if report.as_ref().is_ok_and(|report| report.has_no_bin) {
            without_bin.push(index);
        }
        results.push(report.and_then(|report| report.place_of(path)));
    }
    if without_bin.is_empty() {
        return results;
    }
    let files: Vec<&PathBuf> = without_bin.iter().map(|&index| &paths[index]).collect();
    for (index, report) in without_bin.into_iter().zip(delete(&files, false)) {
        results[index] = report.and_then(|report| report.place_of(&paths[index]));
    }
    results
}

/// Deletes files in one operation, and tells what became of each. With
/// `needs_bin`, those that have no bin stay. Otherwise, Windows asks whether all
/// may go for good.
fn delete(paths: &[&PathBuf], needs_bin: bool) -> Vec<Result<Report>> {
    let operation = match new_operation(needs_bin) {
        Ok(operation) => operation,
        Err(error) => return paths.iter().map(|_| Err(error.clone().into())).collect(),
    };
    let watchers: Vec<WindowsResult<Watcher>> = paths
        .iter()
        .map(|path| add(&operation, path, needs_bin))
        .collect();
    // Windows does not accept an operation without files.
    let outcome = match watchers.iter().any(Result::is_ok) {
        true => unsafe { operation.PerformOperations() },
        false => Ok(()),
    };
    let reports = watchers.into_iter();
    reports
        .map(|watcher| Ok(watcher?.report(&outcome)))
        .collect()
}

fn new_operation(needs_bin: bool) -> WindowsResult<IFileOperation> {
    let mut flags = FOF_NOERRORUI | FOF_SILENT;
    if needs_bin {
        flags |= FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_WANTNUKEWARNING;
    }
    unsafe {
        let operation: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
        operation.SetOperationFlags(flags)?;
        // Otherwise, a question could be behind the window.
        if let Some(window) = single_instance::window() {
            operation.SetOwnerWindow(window)?;
        }
        Ok(operation)
    }
}

fn add(operation: &IFileOperation, path: &Path, needs_bin: bool) -> WindowsResult<Watcher> {
    let watcher = Watcher::new(needs_bin);
    let sink: IFileOperationProgressSink = watcher.clone().into();
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None)?;
        operation.DeleteItem(&item, &sink)?;
    }
    Ok(watcher)
}

#[cfg(test)]
mod tests {
    use std::os::windows::fs::OpenOptionsExt;

    use shadowcut_platform::ComGuard;

    use super::*;

    #[test]
    fn reports_missing_files() {
        let _com = ComGuard::for_shell();
        assert!(recycle(Path::new(r"C:\no such file.mp4")).is_err());
        assert!(recycle_all(&[]).is_empty());
    }

    #[test]
    fn a_file_that_cannot_go_does_not_hold_up_the_others() {
        const FILE_SHARE_READ: u32 = 1;
        let _com = ComGuard::for_shell();
        let folder = std::env::temp_dir().join(format!("shadowcut-recycle-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let files = ["One.mp4", "Two.mp4", "Three.mp4"].map(|name| folder.join(name));
        for file in &files {
            std::fs::write(file, "clip").unwrap();
        }
        let mut options = std::fs::OpenOptions::new();
        let playing = options.read(true).share_mode(FILE_SHARE_READ);
        let playing = playing.open(&files[1]).unwrap();

        let results = recycle_all(&files);
        assert!(results[1].is_err() && files[1].exists());
        for index in [0, 2] {
            let place = results[index].as_ref().unwrap().as_ref().unwrap();
            assert!(place.exists() && !files[index].exists());
            // Nothing of this stays in the bin of the user.
            let name = place.file_name().unwrap().to_string_lossy();
            let note = place.with_file_name(name.replacen("$R", "$I", 1));
            std::fs::remove_file(place).unwrap();
            std::fs::remove_file(note).unwrap();
        }
        drop(playing);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
