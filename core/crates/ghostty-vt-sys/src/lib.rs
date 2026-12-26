//! libghostty-vt, linked. Its bindings come with the terminal (docs/rust.md,
//! Ghostty's terminal core); here is only what says how it was built.
#![allow(unsafe_code)] // C functions.

use std::ffi::{c_int, c_void};

unsafe extern "C" {
    fn ghostty_build_info(data: c_int, out: *mut c_void) -> c_int;
}

/// How Zig compiled the library (`GhosttyOptimizeMode`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OptimizeMode {
    Debug,
    ReleaseSafe,
    ReleaseSmall,
    ReleaseFast,
}

/// The mode the linked library was built in, or `None` when it can't say.
pub fn optimize_mode() -> Option<OptimizeMode> {
    const GHOSTTY_BUILD_INFO_OPTIMIZE: c_int = 4;
    const GHOSTTY_SUCCESS: c_int = 0;
    let mut mode: c_int = -1;
    // SAFETY: for OPTIMIZE the library writes one GhosttyOptimizeMode, a C int.
    let result = unsafe {
        ghostty_build_info(GHOSTTY_BUILD_INFO_OPTIMIZE, std::ptr::from_mut(&mut mode).cast())
    };
    if result != GHOSTTY_SUCCESS {
        return None;
    }
    match mode {
        0 => Some(OptimizeMode::Debug),
        1 => Some(OptimizeMode::ReleaseSafe),
        2 => Some(OptimizeMode::ReleaseSmall),
        3 => Some(OptimizeMode::ReleaseFast),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// In a debug build of ours too: Cargo's profile once made it Zig's Debug.
    #[test]
    fn is_always_optimised() {
        assert_eq!(optimize_mode(), Some(OptimizeMode::ReleaseFast));
    }
}
