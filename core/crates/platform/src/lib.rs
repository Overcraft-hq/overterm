//! The one crate that knows which system it runs on (being built).

mod folders;
pub mod process;
pub mod secrets;
pub mod trash;
pub mod watch;

pub use folders::{App, Folder, Folders};
