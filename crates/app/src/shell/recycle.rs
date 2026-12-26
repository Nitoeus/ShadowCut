use std::path::Path;

use anyhow::{Result, bail};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::Win32::UI::Shell::{
    FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FOF_WANTNUKEWARNING,
    FileOperation, IFileOperation, IShellItem, SHCreateItemFromParsingName,
};
use windows::core::HSTRING;

/// Moves a file to the recycle bin. Windows asks first if it is too large for
/// that and would be gone for good.
pub fn recycle(path: &Path) -> Result<()> {
    unsafe {
        let operation: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
        operation.SetOperationFlags(
            FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT | FOF_WANTNUKEWARNING,
        )?;
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None)?;
        operation.DeleteItem(&item, None)?;
        operation.PerformOperations()?;
        if operation.GetAnyOperationsAborted()?.as_bool() {
            bail!("{} was not deleted", path.display());
        }
    }
    Ok(())
}

/// Does the same with several files. One that cannot go does not hold up the
/// others. Returns the first problem.
pub fn recycle_all(paths: &[impl AsRef<Path>]) -> Result<()> {
    let mut first = Ok(());
    for path in paths {
        first = first.and(recycle(path.as_ref()));
    }
    first
}

#[cfg(test)]
mod tests {
    use shadowcut_platform::ComGuard;

    use super::*;

    #[test]
    fn reports_missing_files() {
        let _com = ComGuard::for_shell();
        assert!(recycle(Path::new(r"C:\no such file.mp4")).is_err());
    }
}
