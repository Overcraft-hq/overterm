//! Pictures: read within limits, drawn sharp, moved and zoomed.

mod coding;
mod decode;
mod draw;
mod moving;
mod pixels;
mod place;
mod svg;
mod view;

pub use coding::Coding;
pub use decode::{Decoded, Moves, decode, read};
pub use pixels::Pixels;
pub(crate) use view::PictureView;

#[cfg(test)]
pub(crate) use decode::tests::blinking;
