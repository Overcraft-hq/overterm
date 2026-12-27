//! 3D models: what is drawn, from where, and how.

pub mod camera;
pub mod draw;
pub mod facts;
mod names;
mod rough;
pub mod scene;
mod vector;
mod view;

mod viewing;

pub use camera::{Camera, View, grid_step};
pub use draw::{Renderer, Style};
pub use scene::Scene;

pub(crate) use view::ModelView;
pub use viewing::Viewing;

#[cfg(test)]
pub(crate) mod tests;
