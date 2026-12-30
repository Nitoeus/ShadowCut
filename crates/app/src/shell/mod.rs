//! What Windows Explorer does for us.

mod after_events;
mod clipboard;
mod drag_out;
mod drop_in;
mod explorer_window;
mod folder_picker;
mod launch;
mod local_time;
mod media_info;
pub mod mouse;
mod move_file;
mod recycle;
mod recycle_report;

pub use after_events::after_events;
pub use clipboard::copy_files;
pub use drag_out::{DragEnd, drag_out};
pub use drop_in::accept_files;
pub use folder_picker::{pick_file, pick_folder};
pub use launch::{open_folder, open_page, show_in_folder};
pub use local_time::{Day, day, local_date, local_hour, local_time, short_day, weekday_and_day};
pub use media_info::{clear_icon, duration, icon, picture};
pub use move_file::move_file;
pub use recycle::{recycle, recycle_all};
