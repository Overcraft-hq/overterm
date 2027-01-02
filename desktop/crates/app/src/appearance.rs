//! What GPUI draws otherwise than today's app does on a Mac, set right through
//! the system.

#![cfg_attr(target_os = "macos", allow(unsafe_code, reason = "a layer reached through its view"))]

use gpui::{App, Entity, Window};
use overterm_platform::Platform;

use crate::settings::Settings;

/// Whether what moves by itself does: as the person has it here, else as the system does.
/// GPUI's own animations go by it, and so do the pictures in the preview.
pub fn moves(settings: &Entity<Settings>, platform: &Platform, cx: &mut App) {
    let reduced = settings.read(cx).reduces_motion(platform.reduces_motion());
    cx.set_reduce_motion(reduced);
}

/// Letters as thick as their font has them, as Ghostty draws them, or bolder:
/// what the system makes of light ones for a program that says nothing. All of
/// the app's text goes by it. Before the first letter: it is asked once.
///
/// The system looks only into the preferences it keeps for the app, so the
/// answer is written there. `isolated` writes nothing: GPUI alone hears of it
/// then, and letters stay a little bolder (docs/rust.md, Beside Ghostty's
/// drawing).
pub fn thicken(thicken: bool, isolated: bool) {
    #[cfg(target_os = "macos")]
    {
        use objc2::runtime::AnyObject;
        use objc2_foundation::{NSDictionary, NSNumber, NSString, NSUserDefaults};
        let key = NSString::from_str("AppleFontSmoothing");
        let defaults = NSUserDefaults::standardUserDefaults();
        if isolated && !thicken {
            let none = NSNumber::new_i32(0);
            let none = NSDictionary::<NSString, AnyObject>::from_slices(&[&*key], &[&none]);
            // SAFETY: a number is what the system keeps there.
            unsafe { defaults.registerDefaults(&none) };
        } else if !isolated && !thicken {
            defaults.setInteger_forKey(0, &key);
        } else if !isolated {
            defaults.removeObjectForKey(&key);
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (thicken, isolated);
}

/// Says what the window's colours are: sRGB. GPUI says nothing, and the system
/// then takes them for the screen's own, too vivid on a screen that has more.
pub fn true_colors(window: &Window) {
    #[cfg(target_os = "macos")]
    {
        use objc2::rc::Retained;
        use objc2_app_kit::NSView;
        use objc2_core_graphics::{CGColorSpace, kCGColorSpaceSRGB};
        use objc2_quartz_core::CAMetalLayer;
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let Ok(handle) = HasWindowHandle::window_handle(window) else { return };
        let RawWindowHandle::AppKit(handle) = handle.as_raw() else { return };
        // SAFETY: the window is alive, its view with it, and this is the main
        // thread, where windows are.
        let view: &NSView = unsafe { handle.ns_view.cast().as_ref() };
        let layer = view.layer().map(Retained::downcast::<CAMetalLayer>);
        // SAFETY: a constant of the system's.
        let space = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }));
        match (layer, space) {
            (Some(Ok(layer)), Some(space)) => layer.setColorspace(Some(&space)),
            _ => eprintln!("overterm: the window's colours are the screen's own"),
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = window;
}

/// Where a Mac's three buttons are, from the window's top left: left, top,
/// width and height.
#[cfg(feature = "diagnose")]
pub fn lights(window: &Window) -> Vec<(&'static str, [f64; 4])> {
    #[cfg(target_os = "macos")]
    {
        use objc2_app_kit::{NSView, NSWindowButton};
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let Ok(handle) = HasWindowHandle::window_handle(window) else { return Vec::new() };
        let RawWindowHandle::AppKit(handle) = handle.as_raw() else { return Vec::new() };
        // SAFETY: as in `true_colors`.
        let view: &NSView = unsafe { handle.ns_view.cast().as_ref() };
        let Some(window) = view.window() else { return Vec::new() };
        let height = window.frame().size.height;
        let buttons = [
            ("close", NSWindowButton::CloseButton),
            ("minimize", NSWindowButton::MiniaturizeButton),
            ("zoom", NSWindowButton::ZoomButton),
        ];
        let place = |button| {
            let button = window.standardWindowButton(button)?;
            let place = button.convertRect_toView(button.bounds(), None);
            let (at, size) = (place.origin, place.size);
            Some([at.x, height - at.y - size.height, size.width, size.height])
        };
        buttons.into_iter().filter_map(|(name, button)| Some((name, place(button)?))).collect()
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = window;
        Vec::new()
    }
}
