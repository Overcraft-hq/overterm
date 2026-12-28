//! The window through GPUI's test window: no program runs in it, and nothing
//! of the person's is read.

mod answering;
mod aside;
mod asking;
mod attending;
mod checkout;
mod closing;
mod commands;
mod confirming;
mod corner;
mod dropping;
mod free;
mod hover;
mod islands;
mod list;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod measure;
mod moving;
mod over;
mod pasting;
mod peek;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod pictures;
mod place;
mod quitting;
mod random;
mod rows;
mod selecting;
mod session;
mod sheet;
mod sidebar;
mod splits;
mod strip;
mod support;
mod suspending;
mod tabs;
