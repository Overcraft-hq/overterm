//! What is drawn apart from the interface, for it to show.

/// Blue, green, red and alpha a pixel, the first row on top.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bitmap {
    pub width: usize,
    pub height: usize,
    pub bgra: Vec<u8>,
}
