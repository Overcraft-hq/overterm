//! PDF as something to look at: any part of a page as pixels, at any size, and
//! its words with the place of each letter, to be searched and copied.
//!
//! A PDF comes from anywhere, so nothing here is to be called with one but
//! [`Reader`]: it starts `overterm-page`, a process with no way to a file, a
//! network or another process, and asks it for one page after the other. No
//! link in it is followed and none of its scripts run: `hayro`, which draws
//! it, has neither, and couldn't reach anything if it had.
//!
//! One reader on every system. It was held against macOS' own on 1,643 files
//! (docs/rust.md, Previews) and lost nothing but the fonts that a file only
//! names, which the app hands in.

mod draw;
mod fonts;
mod letters;
pub mod process;
#[cfg(feature = "test-support")]
pub mod test_support;

pub use draw::{Area, MOST, Picture, SIDE};
pub use letters::Letters;
pub use process::{Document, FILE, Page, Password, Reader, Refused, Undone};
