use std::ffi::c_void;

use windows::Win32::System::Memory::{HeapOptimizeResources, HeapSetInformation};
use windows::Win32::System::ProcessStatus::EmptyWorkingSet;
use windows::Win32::System::SystemServices::{
    HEAP_OPTIMIZE_RESOURCES_CURRENT_VERSION, HEAP_OPTIMIZE_RESOURCES_INFORMATION,
};
use windows::Win32::System::Threading::GetCurrentProcess;

/// Gives memory back to Windows that was only needed for finished work.
///
/// Graphics drivers keep much of it for later. What is still used after all
/// returns by itself, so this belongs after something large, not into a loop.
pub fn release_unused_memory() {
    let request = HEAP_OPTIMIZE_RESOURCES_INFORMATION {
        Version: HEAP_OPTIMIZE_RESOURCES_CURRENT_VERSION,
        Flags: 0,
    };
    // Both only save memory, so nothing depends on their success.
    unsafe {
        let _ = HeapSetInformation(
            None,
            HeapOptimizeResources,
            Some(std::ptr::from_ref(&request).cast::<c_void>()),
            size_of_val(&request),
        );
        let _ = EmptyWorkingSet(GetCurrentProcess());
    }
}
