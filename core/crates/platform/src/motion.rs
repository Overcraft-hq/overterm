//! Whether the person asked the system for less motion: a change is to land in one step
//! then, and nothing moves that nobody started.
//!
//! - **macOS**: Reduce Motion, in Accessibility.
//! - **Windows**: Animation effects, in Accessibility, off.
//! - **Linux**: every desktop keeps it in a place of its own: not read.

#![cfg_attr(windows, allow(unsafe_code, reason = "Windows has it behind a C call"))]

/// None where that isn't known.
#[cfg(target_os = "macos")]
#[expect(clippy::unnecessary_wraps, reason = "elsewhere it isn't known")]
pub(crate) fn is_reduced() -> Option<bool> {
    Some(objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion())
}

#[cfg(windows)]
pub(crate) fn is_reduced() -> Option<bool> {
    use windows::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
    };
    use windows::core::BOOL;
    let mut moves = BOOL(1);
    let none = SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0);
    // SAFETY: with this question the system writes one BOOL there.
    let asked = unsafe {
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some((&raw mut moves).cast()), none)
    };
    asked.ok().map(|()| !moves.as_bool())
}

#[cfg(not(any(target_os = "macos", windows)))]
pub(crate) fn is_reduced() -> Option<bool> {
    None
}
