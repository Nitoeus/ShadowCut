//! GPU screen capture. Frames stay in video memory as D3D11 textures.

mod display;
mod error;
mod gpu;
mod pacing;
mod session;

pub use display::Display;
pub use error::{CaptureError, Result};
pub use gpu::GpuDevice;
pub use pacing::FramePacer;
pub use session::{CaptureOptions, CaptureSession, Frame};
