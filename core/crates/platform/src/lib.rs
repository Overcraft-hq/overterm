//! The one crate that knows which system it runs on. Every other one starts
//! its programs, opens its terminals, watches its files, keeps its secrets,
//! deletes to the trash and finds its folders through here.
//!
//! | | What | macOS | Linux | Windows |
//! |---|---|---|---|---|
//! | [`process`] | programs, services, terminals | `posix_spawn`, a pty | `fork`, a pty | job objects, `ConPTY` |
//! | [`watch`] | changes in folders | `FSEvents` | inotify | `ReadDirectoryChangesW` |
//! | [`secrets`] | passwords and keys | the login keychain | the Secret Service | the Credential Manager |
//! | [`sealed`] | a file that is read as it was looked at | an open file without a name | the same | a file and copies nobody else can change |
//! | [`kept`] | Overterm's own small files, whole and this user's alone | the same everywhere | | |
//! | [`transfer`] | moving and copying over nothing | `renameatx_np`, a clone | `renameat2` | `MoveFileExW` |
//! | [`trash`] | deleting | `NSFileManager` | the freedesktop specification | `IFileOperation` |
//! | [`secure_input`] | what is typed kept from other programs | Secure Event Input | nothing | nothing |
//! | [`pasteboard`] | the clipboard, as its history reads it | `NSPasteboard` | nothing | the clipboard's sequence number |
//! | [`hot_key`] | a key taken from every app | Carbon's hot keys | nothing | `RegisterHotKey` |
//! | [`awake`] | no sleep while something runs | a power assertion | nothing | the execution state |
//! | [`Platform::reduces_motion`] | whether less is to move | Reduce Motion | not read | Animation effects |
//! | [`Platform::increases_contrast`] | whether more contrast is asked | Increase Contrast | not read | a contrast theme |
//! | [`Platform::differentiates_without_colour`] | whether colour alone says too little | Differentiate Without Colour | not read | nothing |
//! | [`wsl`] | a Linux beside Windows | nothing | nothing | text only so far |
//! | [`handover`] | a link or a file given to a second start | nothing | a socket | a named pipe |
//! | [`Platform`] | folders, and the switch of an isolated run | `~/Library` | XDG | `%APPDATA%` |
//!
//! What a system hasn't got answers with an error that says so, never a panic.
//!
//! # Rules
//!
//! - `main` begins with [`process::warden::run_if_asked`], makes one
//!   [`Platform`] and one [`process::Processes`], and hands them on. There is
//!   no global of either.
//! - Everything here blocks, on purpose ([`process`] says why): none of it on
//!   the interface's thread. [`process::Runner`] gives futures.
//!   ([`secure_input`], [`awake`], [`pasteboard`], [`hot_key`],
//!   [`Platform::reduces_motion`], [`Platform::increases_contrast`] and
//!   [`Platform::differentiates_without_colour`] are the exceptions.)
//! - A test makes [`Platform::isolated`]; the person's is refused to it.

pub mod awake;
mod checkout;
mod deleted;
mod environment;
mod folders;
pub mod handover;
pub mod hot_key;
pub mod kept;
mod machine;
mod motion;
pub mod openers;
pub mod pasteboard;
mod platform;
mod private;
pub mod process;
mod real;
pub mod sealed;
pub mod secrets;
pub mod secure_input;
pub mod transfer;
pub mod trash;
mod unanswered;
pub mod watch;
#[cfg(windows)]
mod win32;
pub mod wsl;

pub use checkout::{checkout_of, watched_from};
pub use deleted::is_deleted;
pub use environment::is_a_way_in;
pub use folders::{App, Folder, Folders};
pub use machine::{Machine, is_this_machine, this_boot, this_machine};
pub use platform::{HANDED, ISOLATED, Platform};
pub use private::{is_ours_alone, make as make_private};
pub use real::real_path;
pub use unanswered::Unanswered;
