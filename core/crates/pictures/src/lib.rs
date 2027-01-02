//! Pictures as something to draw: pixels in the screen's colours, turned the
//! way they are meant, and one after the other where they move.
//!
//! The files come from anywhere, so nothing here is to be called with one but
//! [`process::Reader`]: it starts `overterm-picture`, a process with no way to
//! a file, a network or another process, and gets the pixels back. What a file
//! says of its size is held against limits there before anything is made of
//! it, and again on the way back.

mod bitmap;
mod coding;
#[cfg(target_os = "macos")]
pub mod core_graphics;
mod decode;
mod fonts;
#[cfg(target_os = "macos")]
mod heic;
mod moving;
pub mod process;
mod svg;

pub use bitmap::Bitmap;
pub use coding::Coding;
pub use decode::{FILE, SIDE};
pub use process::{Decoded, Frame, Moves, Playing, Reader};
