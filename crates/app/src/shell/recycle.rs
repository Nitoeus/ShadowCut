use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use anyhow::{Result, bail};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree};
use windows::Win32::UI::Shell::{
    FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FOF_WANTNUKEWARNING,
    FileOperation, IFileOperation, IFileOperationProgressSink, IFileOperationProgressSink_Impl,
    IShellItem, SHCreateItemFromParsingName, SIGDN_FILESYSPATH,
};
use windows::core::{HRESULT, HSTRING, PCWSTR, Ref, Result as WindowsResult, implement};

type Place = Arc<Mutex<Option<PathBuf>>>;

/// Moves a file to the recycle bin and returns its place there. Windows asks
/// first if it is too large for that and would be gone for good, which returns
/// nothing.
pub fn recycle(path: &Path) -> Result<Option<PathBuf>> {
    let place = Place::default();
    unsafe {
        let operation: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
        operation.SetOperationFlags(
            FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT | FOF_WANTNUKEWARNING,
        )?;
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None)?;
        let watcher: IFileOperationProgressSink = Watcher(Arc::clone(&place)).into();
        operation.DeleteItem(&item, &watcher)?;
        operation.PerformOperations()?;
        if operation.GetAnyOperationsAborted()?.as_bool() {
            bail!("{} was not deleted", path.display());
        }
    }
    let place = place.lock().unwrap_or_else(PoisonError::into_inner).take();
    Ok(place)
}

/// Learns where a deleted file went.
#[implement(IFileOperationProgressSink)]
struct Watcher(Place);

/// The path of a file, if it has one.
fn path_of(item: &IShellItem) -> Option<PathBuf> {
    unsafe {
        let name = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = name.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(name.as_ptr().cast()));
        path
    }
}

impl IFileOperationProgressSink_Impl for Watcher_Impl {
    fn PostDeleteItem(
        &self,
        _flags: u32,
        _item: Ref<IShellItem>,
        _result: HRESULT,
        created: Ref<IShellItem>,
    ) -> WindowsResult<()> {
        let place = created.as_ref().and_then(path_of);
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = place;
        Ok(())
    }

    // Everything else does not matter here.

    fn StartOperations(&self) -> WindowsResult<()> {
        Ok(())
    }

    fn FinishOperations(&self, _result: HRESULT) -> WindowsResult<()> {
        Ok(())
    }

    fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> WindowsResult<()> {
        Ok(())
    }

    fn PostRenameItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> WindowsResult<()> {
        Ok(())
    }

    fn PreMoveItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
    ) -> WindowsResult<()> {
        Ok(())
    }

    fn PostMoveItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> WindowsResult<()> {
        Ok(())
    }

    fn PreCopyItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
    ) -> WindowsResult<()> {
        Ok(())
    }

    fn PostCopyItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> WindowsResult<()> {
        Ok(())
    }

    fn PreDeleteItem(&self, _: u32, _: Ref<IShellItem>) -> WindowsResult<()> {
        Ok(())
    }

    fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> WindowsResult<()> {
        Ok(())
    }

    fn PostNewItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: &PCWSTR,
        _: u32,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> WindowsResult<()> {
        Ok(())
    }

    fn UpdateProgress(&self, _total: u32, _done: u32) -> WindowsResult<()> {
        Ok(())
    }

    fn ResetTimer(&self) -> WindowsResult<()> {
        Ok(())
    }

    fn PauseTimer(&self) -> WindowsResult<()> {
        Ok(())
    }

    fn ResumeTimer(&self) -> WindowsResult<()> {
        Ok(())
    }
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
