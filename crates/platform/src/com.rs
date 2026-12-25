use std::marker::PhantomData;
use std::sync::Once;

use windows::Win32::System::Com::{
    COINIT, COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED, CoIncrementMTAUsage, CoInitializeEx,
    CoUninitialize,
};

/// Keeps COM and its libraries loaded until the program ends.
///
/// The `windows` crate remembers parts of these libraries for later. Windows would
/// unload them with the last [`ComGuard`], and using them again would crash.
pub fn keep_com_loaded() {
    static KEPT: Once = Once::new();
    KEPT.call_once(|| {
        // Fails only without memory. Nothing gives the usage back on purpose.
        let _ = unsafe { CoIncrementMTAUsage() };
    });
}

/// Keeps COM ready on the current thread until dropped.
pub struct ComGuard {
    initialized: bool,
    /// COM must be released on the thread that initialized it.
    _not_send: PhantomData<*const ()>,
}

impl ComGuard {
    pub fn new() -> Self {
        Self::with_mode(COINIT_MULTITHREADED)
    }

    /// For dialogs and file operations of Explorer, which need this mode.
    pub fn for_shell() -> Self {
        Self::with_mode(COINIT_APARTMENTTHREADED)
    }

    fn with_mode(mode: COINIT) -> Self {
        // This fails when the thread already uses COM in another mode.
        // COM is usable then too, but it is not ours to release.
        let result = unsafe { CoInitializeEx(None, mode) };
        Self {
            initialized: result.is_ok(),
            _not_send: PhantomData,
        }
    }
}

impl Default for ComGuard {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.initialized {
            unsafe { CoUninitialize() };
        }
    }
}
