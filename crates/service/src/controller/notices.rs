use std::path::PathBuf;
use std::sync::Mutex;

use shadowcut_protocol::{Notice, NoticeKind};

use super::lock;

/// Keeps the newest message for the user until the window and the tray ask.
#[derive(Default)]
pub struct Notices(Mutex<Option<Notice>>);

impl Notices {
    pub fn newest(&self) -> Option<Notice> {
        lock(&self.0).clone()
    }

    pub fn add(&self, kind: NoticeKind, detail: Option<String>, file: Option<PathBuf>) {
        let mut newest = lock(&self.0);
        let id = newest.as_ref().map_or(1, |last| last.id + 1);
        *newest = Some(Notice {
            id,
            kind,
            detail,
            file,
        });
    }

    pub fn add_problem(&self, kind: NoticeKind, error: &anyhow::Error) {
        self.add(kind, Some(format!("{error:#}")), None);
    }
}
