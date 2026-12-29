//! Small Windows helpers shared by the other crates.

mod checksum;
mod clock;
mod com;
mod disk;
mod download;
mod error;
mod file_names;
mod folders;
mod fullscreen;
mod marks;
mod memory;
mod processes;
mod profile;
mod program_names;
mod shader;
mod sources;
mod steam;

pub use checksum::sha256;
pub use clock::time_since_boot;
pub use com::{ComGuard, keep_com_loaded};
pub use disk::free_space;
pub use download::{download, download_with, redirect_of};
pub use error::{During, WindowsError};
pub use file_names::{clean_name, clean_title, new_file, new_picture, new_sound};
pub use folders::{app_data_folder, local_data_folder, videos_folder};
pub use fullscreen::{FullscreenApp, fullscreen_app};
pub use marks::{add_mark, marks_of};
pub use memory::release_unused_memory;
pub use processes::{find_program, parent_processes, process_name, running_programs};
pub use profile::app_name;
pub use program_names::{ENGINE_ENDINGS, without_engine};
pub use shader::{ShaderCode, ShaderError};
pub use sources::{VideoId, set_sources, sources_of};
pub use steam::{SteamGame, steam_cover, steam_games, steam_name};
