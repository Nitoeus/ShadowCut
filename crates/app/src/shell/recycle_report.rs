//! Learns what Windows does with a file that is deleted.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use anyhow::{Result, bail};
use windows::Win32::Foundation::{E_ABORT, E_ACCESSDENIED, ERROR_SHARING_VIOLATION};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{
    COPYENGINE_E_ACCESS_DENIED_SRC, COPYENGINE_E_SHARING_VIOLATION_SRC,
    COPYENGINE_E_USER_CANCELLED, COPYENGINE_S_USER_IGNORED, IFileOperationProgressSink,
    IFileOperationProgressSink_Impl, IShellItem, SIGDN_FILESYSPATH, TSF_DELETE_RECYCLE_IF_POSSIBLE,
};
use windows::core::{Error, HRESULT, PCWSTR, Ref, Result as WindowsResult, implement};

/// What became of a file.
#[derive(Default)]
pub struct Report {
    /// Nothing if Windows did not get to it.
    result: Option<HRESULT>,
    /// Where it is in the recycle bin.
    place: Option<PathBuf>,
    /// It is still there, because it would have been gone for good.
    pub has_no_bin: bool,
}

impl Report {
    /// Where the file is now, if it is in the bin.
    pub fn place_of(self, path: &Path) -> Result<Option<PathBuf>> {
        match self.result {
            // The user kept it.
            Some(COPYENGINE_E_USER_CANCELLED | COPYENGINE_S_USER_IGNORED) => Ok(None),
            Some(result) if result.is_ok() => Ok(self.place),
            Some(result) => bail!("{}: {}", path.display(), reason(result)),
            None => bail!("{} was not deleted", path.display()),
        }
    }
}

/// Windows has a text for its common errors, but not for how this operation
/// calls them.
fn reason(result: HRESULT) -> Error {
    let known = match result {
        COPYENGINE_E_SHARING_VIOLATION_SRC => ERROR_SHARING_VIOLATION.to_hresult(),
        COPYENGINE_E_ACCESS_DENIED_SRC => E_ACCESSDENIED,
        other => other,
    };
    known.into()
}

/// Watches one file of an operation. Clones share what they learn.
#[implement(IFileOperationProgressSink)]
#[derive(Clone)]
pub struct Watcher {
    learned: Arc<Mutex<Report>>,
    /// The file may not go for good.
    needs_bin: bool,
}

impl Watcher {
    pub fn new(needs_bin: bool) -> Self {
        Self {
            learned: Arc::default(),
            needs_bin,
        }
    }

    /// What became of the file. `outcome` is that of the whole operation.
    pub fn report(&self, outcome: &WindowsResult<()>) -> Report {
        let mut report = std::mem::take(&mut *self.lock());
        if let Err(error) = outcome {
            report.result.get_or_insert(error.code());
        }
        report
    }

    fn lock(&self) -> MutexGuard<'_, Report> {
        self.learned.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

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
    /// Without a bin, such as on a USB stick or a network drive, Windows would
    /// delete the file for good and not even ask. Only the flags tell that.
    fn PreDeleteItem(&self, flags: u32, _item: Ref<IShellItem>) -> WindowsResult<()> {
        let has_bin = flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 != 0;
        if self.needs_bin && !has_bin {
            self.lock().has_no_bin = true;
            return Err(E_ABORT.into());
        }
        Ok(())
    }

    fn PostDeleteItem(
        &self,
        _flags: u32,
        _item: Ref<IShellItem>,
        result: HRESULT,
        created: Ref<IShellItem>,
    ) -> WindowsResult<()> {
        let mut report = self.lock();
        report.result = Some(result);
        report.place = created.as_ref().and_then(path_of);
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
    use windows::Win32::Foundation::{E_FAIL, S_OK};
    use windows::Win32::UI::Shell::COPYENGINE_S_DONT_PROCESS_CHILDREN;

    use super::*;

    const RECYCLE: u32 = TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32;

    #[test]
    fn a_file_without_a_bin_stays_unless_the_user_agreed() {
        let watcher = Watcher::new(true);
        let sink: IFileOperationProgressSink = watcher.clone().into();
        assert!(unsafe { sink.PreDeleteItem(RECYCLE | 2, None) }.is_ok());
        assert!(!watcher.report(&Ok(())).has_no_bin);
        assert!(unsafe { sink.PreDeleteItem(2, None) }.is_err());
        assert!(watcher.report(&Ok(())).has_no_bin);

        let sink: IFileOperationProgressSink = Watcher::new(false).into();
        assert!(unsafe { sink.PreDeleteItem(2, None) }.is_ok());
    }

    #[test]
    fn tells_apart_what_was_kept_and_what_failed() {
        let path = Path::new(r"E:\Clips\One.mp4");
        let place = |result, outcome: &WindowsResult<()>| {
            let watcher = Watcher::new(true);
            watcher.lock().result = result;
            watcher.report(outcome).place_of(path)
        };
        let is_kept = |result, outcome| matches!(place(result, outcome), Ok(None));
        assert!(is_kept(Some(COPYENGINE_S_DONT_PROCESS_CHILDREN), &Ok(())));
        assert!(is_kept(Some(COPYENGINE_S_USER_IGNORED), &Ok(())));
        // The user stopped everything before Windows got to this file.
        assert!(is_kept(None, &Err(COPYENGINE_E_USER_CANCELLED.into())));

        assert!(place(None, &Ok(())).is_err());
        assert!(place(None, &Err(E_FAIL.into())).is_err());
        assert!(place(Some(S_OK), &Err(E_FAIL.into())).is_ok());
        let error = place(Some(COPYENGINE_E_SHARING_VIOLATION_SRC), &Ok(()));
        let text = error.unwrap_err().to_string();
        assert!(text.starts_with(r"E:\Clips\One.mp4: ") && text.contains("0x80070020"));
    }
}
