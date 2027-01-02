//! Files as something else than text: 3D models, pictures, tables, PDF, office
//! documents. The app asks [`Preview::of`] which of them a file is, and opens a
//! [`PreviewPane`] for it as it opens the editor's pane for text.

mod bitmap;
mod keys;
mod kind;
mod look;
pub mod model;
mod office;
mod pages;
mod pane;
pub mod picture;
mod pointer;
mod surface;
mod table;
#[cfg(test)]
mod tests;
mod threads;
mod watch;

pub use bitmap::Bitmap;
pub use keys::{Command, bind_keys};
pub use kind::{HEAD, Kind, Preview};
pub use look::{Look, switch};
pub use office::FirstPage;
pub use pane::{PreviewPane, READERS, Readers};
#[cfg(feature = "diagnose")]
pub use surface::Seen;
