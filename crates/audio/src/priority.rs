use std::marker::PhantomData;

use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Threading::{
    AvRevertMmThreadCharacteristics, AvSetMmThreadCharacteristicsW,
};
use windows::core::w;

/// Asks Windows to run the current thread on time, even while a game uses every core.
pub(crate) struct AudioPriority {
    task: Option<HANDLE>,
    /// The priority belongs to the thread that asked for it.
    _not_send: PhantomData<*const ()>,
}

impl AudioPriority {
    pub fn new() -> Self {
        let mut task_index = 0;
        // Capture still works without it, only with less protection from load.
        let task = unsafe { AvSetMmThreadCharacteristicsW(w!("Audio"), &mut task_index) }.ok();
        Self {
            task,
            _not_send: PhantomData,
        }
    }
}

impl Drop for AudioPriority {
    fn drop(&mut self) {
        if let Some(task) = self.task {
            // Fails only if the thread is already shutting down.
            let _ = unsafe { AvRevertMmThreadCharacteristics(task) };
        }
    }
}
