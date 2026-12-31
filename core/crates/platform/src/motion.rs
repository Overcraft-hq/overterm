//! Whether the person asked the system for less motion: a change is to land in one step
//! then, and nothing moves that nobody started. And for more contrast, and for status
//! said by more than colour.
//!
//! - **macOS**: Reduce Motion, Increase Contrast and Differentiate Without Colour, in
//!   Accessibility.
//! - **Windows**: Animation effects, in Accessibility, off; a contrast theme. It has no
//!   Differentiate Without Colour.
//! - **Linux**: every desktop keeps them in a place of its own: not read.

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

/// Whether the person asked the system for more contrast: macOS's Increase
/// Contrast, a contrast theme on Windows. None where that isn't known.
#[cfg(target_os = "macos")]
#[expect(clippy::unnecessary_wraps, reason = "elsewhere it isn't known")]
pub(crate) fn is_more_contrast() -> Option<bool> {
    Some(objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldIncreaseContrast())
}

#[cfg(windows)]
pub(crate) fn is_more_contrast() -> Option<bool> {
    use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
    use windows::Win32::UI::WindowsAndMessaging::{
        SPI_GETHIGHCONTRAST, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
    };
    let size = u32::try_from(size_of::<HIGHCONTRASTW>()).ok()?;
    let mut contrast = HIGHCONTRASTW { cbSize: size, ..HIGHCONTRASTW::default() };
    let none = SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0);
    // SAFETY: with this question the system fills in one HIGHCONTRASTW of the size it is told.
    let asked = unsafe {
        SystemParametersInfoW(SPI_GETHIGHCONTRAST, size, Some((&raw mut contrast).cast()), none)
    };
    asked.ok().map(|()| contrast.dwFlags.0 & HCF_HIGHCONTRASTON.0 != 0)
}

#[cfg(not(any(target_os = "macos", windows)))]
pub(crate) fn is_more_contrast() -> Option<bool> {
    None
}

/// Whether the person asked for what colour says to be said otherwise too:
/// macOS's Differentiate Without Colour. No other system has it.
#[cfg(target_os = "macos")]
#[expect(clippy::unnecessary_wraps, reason = "elsewhere it isn't known")]
pub(crate) fn is_without_colour() -> Option<bool> {
    let workspace = objc2_app_kit::NSWorkspace::sharedWorkspace();
    Some(workspace.accessibilityDisplayShouldDifferentiateWithoutColor())
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn is_without_colour() -> Option<bool> {
    None
}
