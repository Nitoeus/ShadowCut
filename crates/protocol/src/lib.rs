//! Messages between the window and the background service.

mod messages;
mod pipe;

pub use messages::{DisplayInfo, Notice, NoticeKind, Request, Response, Status};
pub use pipe::{ConnectionError, send, serve, service_pipe};
