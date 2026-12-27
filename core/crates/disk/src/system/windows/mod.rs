//! Windows: a folder's listing has its files' sizes and numbers.
//!
//! How many names a file has isn't in it: only the opened file tells, so it is
//! asked where package managers link files into a project, and of a file that is
//! met twice. What is in the cloud shows its attributes and is never opened for
//! reading. A junction, and a disk that is mounted in a folder, count as links.

#[cfg(windows)]
#[allow(unsafe_code, reason = "Windows' calls")]
pub mod calls;
#[cfg_attr(not(windows), allow(dead_code, reason = "tested on every system"))]
mod listing;

#[cfg(windows)]
pub use self::calls::{Reader, is_mount, look, quiet, volume};
#[cfg(windows)]
pub use self::listing::{plain, verbatim};
