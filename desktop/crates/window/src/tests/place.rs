//! Where a window is, and where the next one is opened.

use gpui::{Bounds, Pixels, TestAppContext, WindowBounds, WindowOptions, point, px, size};
use overterm_layout::WindowPlace;

use super::support::Stage;
use crate::{Where, options};

fn place(stage: &mut Stage) -> WindowPlace {
    stage.cx.run_until_parked();
    stage.read(|it, cx| it.session(|_| None, |_| None, |_| None, cx).window.unwrap())
}

fn opened(place: &Where, stage: &mut Stage) -> WindowOptions {
    stage.cx.update(|_, cx| options("Overterm", place, cx))
}

fn at(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
    Bounds { origin: point(px(x), px(y)), size: size(px(width), px(height)) }
}

/// The test's screen is 1920 by 1080, and has no bar.
#[gpui::test]
fn a_window_is_opened_where_it_was(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    let first = opened(&Where::Middle, &mut stage);
    assert_eq!(first.window_bounds, Some(WindowBounds::Windowed(at(360., 140., 1200., 800.))));
    stage.cx.simulate_resize(size(px(900.), px(700.)));
    let was = place(&mut stage);
    assert_eq!((was.width, was.height), (900., 700.));
    assert!(was.screen.is_some() && !was.is_full_screen && !was.is_maximized);
    let there = WindowPlace { x: 300., y: 200., ..was };
    let again = opened(&Where::There(there.clone()), &mut stage);
    assert_eq!(again.window_bounds, Some(WindowBounds::Windowed(at(300., 200., 900., 700.))));
    assert_eq!(again.display_id, stage.cx.update(|_, cx| Some(cx.primary_display()?.id())));
    // Its screen is gone: all of it on the one that is there.
    let gone = WindowPlace { screen: Some("another".into()), x: 1500., ..there.clone() };
    let again = opened(&Where::There(gone), &mut stage);
    assert_eq!(again.window_bounds, Some(WindowBounds::Windowed(at(1020., 200., 900., 700.))));
    // What the file says is no place of a window.
    let none = WindowPlace { width: 0., ..there.clone() };
    assert_eq!(opened(&Where::There(none), &mut stage).window_bounds, first.window_bounds);
    let beside = opened(&Where::Beside(there), &mut stage);
    assert_eq!(beside.window_bounds, Some(WindowBounds::Windowed(at(328., 228., 900., 700.))));
}

#[gpui::test]
fn a_window_that_filled_the_screen_does_again(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    stage.cx.simulate_resize(size(px(900.), px(700.)));
    place(&mut stage);
    stage.cx.update(|window, _| window.toggle_fullscreen());
    let full = place(&mut stage);
    assert!(full.is_full_screen);
    let again = opened(&Where::There(full.clone()), &mut stage);
    // The size it has once it is no more.
    assert_eq!(again.window_bounds, Some(WindowBounds::Fullscreen(at(0., 0., 900., 700.))));
    // One opened from it doesn't.
    let beside = opened(&Where::Beside(full.clone()), &mut stage);
    assert_eq!(beside.window_bounds, Some(WindowBounds::Windowed(at(28., 28., 900., 700.))));
    stage.cx.update(|window, _| window.toggle_fullscreen());
    assert!(!place(&mut stage).is_full_screen);
    let maximized = WindowPlace { is_full_screen: false, is_maximized: true, ..full };
    let again = opened(&Where::There(maximized), &mut stage);
    assert_eq!(again.window_bounds, Some(WindowBounds::Maximized(at(0., 0., 900., 700.))));
}
