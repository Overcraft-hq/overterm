//! Pictures: read by a program beside the app (`overterm-pictures`), drawn
//! sharp, moved and zoomed.

mod draw;
mod pixels;
mod place;
mod view;

use std::sync::Arc;

use overterm_pictures::{Decoded, Moves};

pub use pixels::Pixels;
pub(crate) use view::PictureView;

/// One that was read, ready to be drawn.
#[derive(Debug, Clone)]
pub(crate) struct Picture {
    /// The first of it, if it moves.
    pub pixels: Arc<Pixels>,
    /// As the file says, turned the way it is shown.
    pub size: (u32, u32),
    pub bytes: u64,
    /// To be played.
    pub moves: Option<Moves>,
    pub note: Option<String>,
}

/// Takes a while for a large one: not on the interface's thread.
impl From<Decoded> for Picture {
    fn from(decoded: Decoded) -> Self {
        let Decoded { bitmap, size, bytes, moves, note } = decoded;
        Self { pixels: Arc::new(Pixels::of(bitmap)), size, bytes, moves, note }
    }
}
