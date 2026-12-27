//! The window through GPUI's test window: no program runs in it, and nothing
//! of the person's is read.

mod closing;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod pictures;
mod random;
mod strip;
mod support;
mod tabs;
