//! Nothing of the person's is read: the folders are made here, and the
//! platform is an isolated one.

mod disk;
mod drag;
mod follow;
mod measure;
mod panel;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod pictures;
mod tree;
