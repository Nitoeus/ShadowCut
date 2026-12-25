//! Hands files over to other programs with the mouse, like Explorer does.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result};
use windows::Win32::Foundation::{
    DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS, HWND, S_OK,
};
use windows::Win32::System::Com::IDataObject;
use windows::Win32::System::Ole::{DROPEFFECT, DROPEFFECT_COPY, IDropSource, IDropSource_Impl};
use windows::Win32::System::SystemServices::{MK_LBUTTON, MODIFIERKEYS_FLAGS};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    BHID_DataObject, ILFree, SHCreateShellItemArrayFromIDLists, SHDoDragDrop, SHParseDisplayName,
};
use windows::core::{BOOL, HRESULT, HSTRING, implement};

use super::mouse;

/// How the files left the mouse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragEnd {
    /// Another program got a copy, or nobody wanted one.
    Finished,
    /// The mouse is back over the window, still with its button down.
    Returned,
}

/// Decides when the drag is over.
#[implement(IDropSource)]
struct Source {
    /// The address of the window. The compiler wants to send this to other
    /// threads, although Windows never does.
    window: usize,
    returned: Arc<AtomicBool>,
}

impl IDropSource_Impl for Source_Impl {
    fn QueryContinueDrag(&self, escape: BOOL, keys: MODIFIERKEYS_FLAGS) -> HRESULT {
        if escape.as_bool() {
            return DRAGDROP_S_CANCEL;
        }
        if keys.0 & MK_LBUTTON.0 == 0 {
            return DRAGDROP_S_DROP;
        }
        let window = HWND(self.window as *mut _);
        if mouse::position().is_some_and(|place| mouse::is_over(window, place)) {
            self.returned.store(true, Ordering::Relaxed);
            return DRAGDROP_S_CANCEL;
        }
        S_OK
    }

    fn GiveFeedback(&self, _effect: DROPEFFECT) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}

/// Follows the mouse until its button is released. Others only get copies, so
/// the files stay where they are. The thread of the window must call this.
pub fn drag_out(window: HWND, files: &[PathBuf]) -> Result<DragEnd> {
    let data = data_object(files)?;
    let returned = Arc::new(AtomicBool::new(false));
    let source: IDropSource = Source {
        window: window.0 as usize,
        returned: Arc::clone(&returned),
    }
    .into();
    unsafe { SHDoDragDrop(Some(window), &data, &source, DROPEFFECT_COPY) }?;
    Ok(if returned.load(Ordering::Relaxed) {
        DragEnd::Returned
    } else {
        DragEnd::Finished
    })
}

/// The files the way Explorer describes them, which every program understands.
fn data_object(files: &[PathBuf]) -> Result<IDataObject> {
    let items = files
        .iter()
        .map(|file| Item::new(file))
        .collect::<Result<Vec<_>>>()?;
    let items: Vec<_> = items.iter().map(|item| item.0.cast_const()).collect();
    let array = unsafe { SHCreateShellItemArrayFromIDLists(&items) }?;
    Ok(unsafe { array.BindToHandler(None, &BHID_DataObject) }?)
}

/// What Explorer calls a file.
struct Item(*mut ITEMIDLIST);

impl Item {
    fn new(file: &Path) -> Result<Self> {
        let mut item = std::ptr::null_mut();
        unsafe { SHParseDisplayName(&HSTRING::from(file), None, &mut item, 0, None) }
            .with_context(|| file.display().to_string())?;
        Ok(Self(item))
    }
}

impl Drop for Item {
    fn drop(&mut self) {
        unsafe { ILFree(Some(self.0)) };
    }
}

#[cfg(test)]
mod tests {
    use shadowcut_platform::ComGuard;
    use windows::Win32::Foundation::POINTL;
    use windows::Win32::System::Ole::{DROPEFFECT_MOVE, IDropTarget};
    use windows::Win32::UI::Shell::{BHID_SFUIObject, IShellItem, SHCreateItemFromParsingName};

    use super::*;

    #[test]
    fn a_folder_of_explorer_gets_copies() {
        let _com = ComGuard::for_shell();
        let folder = std::env::temp_dir().join(format!("shadowcut-drag-{}", std::process::id()));
        let target = folder.join("target");
        std::fs::create_dir_all(&target).unwrap();
        let files = ["ü 1.mp4", "2.mp4"].map(|name| folder.join(name));
        for file in &files {
            std::fs::write(file, "video").unwrap();
        }

        let data = data_object(&files).unwrap();
        let item: IShellItem =
            unsafe { SHCreateItemFromParsingName(&HSTRING::from(target.as_path()), None) }.unwrap();
        let drop: IDropTarget = unsafe { item.BindToHandler(None, &BHID_SFUIObject) }.unwrap();
        // Explorer would move files on the same drive if it were allowed to.
        let mut effect = DROPEFFECT_COPY;
        unsafe {
            drop.DragEnter(&data, MK_LBUTTON, POINTL::default(), &mut effect)
                .unwrap();
            drop.Drop(&data, MK_LBUTTON, POINTL::default(), &mut effect)
                .unwrap();
        }
        assert_ne!(effect, DROPEFFECT_MOVE);
        for file in &files {
            assert!(file.exists());
            assert!(target.join(file.file_name().unwrap()).exists());
        }
        std::fs::remove_dir_all(folder).unwrap();
    }
}
