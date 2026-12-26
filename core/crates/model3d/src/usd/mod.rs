//! USD: layers as text or bytes, or either in a zip.

mod binary;
mod scene;
mod stage;
mod text;
mod value;

pub(crate) use scene::read;
