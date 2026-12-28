//! What keys, the mouse and a trackpad do.

use gpui::{
    Entity, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PinchEvent,
    Pixels, Point, ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext, point, px,
};

use super::{can_read, open, until, with_model};
use crate::PreviewPane;
use crate::model::tests::tower;
use crate::model::{Camera, View, Viewing};

fn viewing<R>(
    pane: &Entity<PreviewPane>,
    cx: &mut VisualTestContext,
    read: impl FnOnce(&mut Viewing) -> R,
) -> R {
    let view = pane.read_with(cx, |pane, _| pane.model().unwrap().clone());
    view.update(cx, |view, _| read(view.viewing()))
}

fn camera(pane: &Entity<PreviewPane>, cx: &mut VisualTestContext) -> Camera {
    viewing(pane, cx, |viewing| viewing.camera)
}

/// Where the model is drawn.
fn place(pane: &Entity<PreviewPane>, cx: &mut VisualTestContext) -> gpui::Bounds<Pixels> {
    pane.read_with(cx, |pane, cx| pane.model().unwrap().read(cx).surface().read(cx).bounds())
}

#[gpui::test]
fn the_keys_of_a_model(cx: &mut TestAppContext) {
    let (pane, cx, _folder) = with_model(tower(), cx);
    for (key, view) in
        [("1", View::Front), ("2", View::Top), ("3", View::Right), ("0", View::Isometric)]
    {
        cx.simulate_keystrokes(key);
        assert_eq!(camera(&pane, cx).view(), Some(view), "{key}");
    }
    let has = |cx: &mut VisualTestContext, of: fn(&Viewing) -> bool| {
        viewing(&pane, cx, |viewing| of(viewing))
    };
    for (key, of) in [
        ("e", (|viewing| viewing.is_edged()) as fn(&Viewing) -> bool),
        ("w", |viewing| viewing.wireframe),
        ("g", |viewing| viewing.grid),
        ("o", |viewing| viewing.camera.is_orthographic),
        ("l", |viewing| viewing.shows_parts),
    ] {
        let before = has(cx, of);
        cx.simulate_keystrokes(key);
        assert_eq!(has(cx, of), !before, "{key}");
        cx.simulate_keystrokes(key);
        assert_eq!(has(cx, of), before, "{key}");
    }
    let before = camera(&pane, cx);
    cx.simulate_keystrokes("=");
    assert!((camera(&pane, cx).half * 1.25 - before.half).abs() < 1e-9);
    cx.simulate_keystrokes("-");
    assert!((camera(&pane, cx).half - before.half).abs() < 1e-9);
    cx.simulate_keystrokes("right");
    // A twelfth of a half turn.
    let turned = before.turn - camera(&pane, cx).turn;
    assert!((turned - std::f64::consts::PI / 12.0).abs() < 1e-9, "{turned}");
    cx.simulate_keystrokes("left shift-up");
    let moved = camera(&pane, cx);
    assert!((moved.turn - before.turn).abs() < 1e-9 && moved.target != before.target);
    cx.simulate_keystrokes("f 0");
    assert_eq!(camera(&pane, cx).view(), Some(View::Isometric));
}

fn drag(
    cx: &mut VisualTestContext,
    button: MouseButton,
    from: Point<Pixels>,
    to: Point<Pixels>,
    modifiers: Modifiers,
) {
    cx.simulate_event(MouseDownEvent {
        button,
        position: from,
        modifiers,
        click_count: 1,
        first_mouse: false,
    });
    cx.simulate_event(MouseMoveEvent { position: to, pressed_button: Some(button), modifiers });
    cx.simulate_event(MouseUpEvent { button, position: to, modifiers, click_count: 1 });
}

#[gpui::test]
fn the_mouse_and_the_trackpad_on_a_model(cx: &mut TestAppContext) {
    let (pane, cx, _folder) = with_model(tower(), cx);
    let bounds = place(&pane, cx);
    let height = f64::from(bounds.size.height);
    let (middle, none) = (bounds.center(), Modifiers::default());
    let before = camera(&pane, cx);

    // Out of the view, too, while the button is held.
    drag(cx, MouseButton::Left, middle, middle + point(px(60.), px(0.)), none);
    let turned = camera(&pane, cx);
    let by = 60.0 / height * std::f64::consts::PI;
    assert!((before.turn - turned.turn - by).abs() < 1e-6, "{before:?} {turned:?} {by}");
    assert_eq!(turned.target, before.target);

    for (button, modifiers) in
        [(MouseButton::Right, none), (MouseButton::Left, Modifiers { shift: true, ..none })]
    {
        let before = camera(&pane, cx);
        drag(cx, button, middle, middle + point(px(0.), px(30.)), modifiers);
        let after = camera(&pane, cx);
        assert!(after.turn == before.turn && after.target != before.target);
    }

    let scroll = |cx: &mut VisualTestContext, delta, modifiers| {
        cx.simulate_event(ScrollEvent { position: middle, delta, modifiers, ..Default::default() });
    };
    let before = camera(&pane, cx);
    scroll(cx, ScrollDelta::Lines(point(0., 1.)), none);
    let nearer = camera(&pane, cx);
    assert!(nearer.half < before.half);
    scroll(cx, ScrollDelta::Pixels(point(px(5.), px(5.))), none);
    let moved = camera(&pane, cx);
    assert!(moved.half == nearer.half && moved.target != nearer.target);
    scroll(cx, ScrollDelta::Pixels(point(px(0.), px(9.))), Modifiers { platform: true, ..none });
    assert!(camera(&pane, cx).half < moved.half);
    let before = camera(&pane, cx);
    cx.simulate_event(PinchEvent { position: middle, delta: 0.25, ..Default::default() });
    assert!((camera(&pane, cx).half * 1.25 - before.half).abs() < 1e-9);

    // The second click of two fits it again.
    for click_count in [1, 2] {
        let button = MouseButton::Left;
        cx.simulate_event(MouseDownEvent {
            button,
            position: middle,
            modifiers: none,
            click_count,
            first_mouse: false,
        });
        cx.simulate_event(MouseUpEvent { button, position: middle, modifiers: none, click_count });
    }
    let fitted = camera(&pane, cx);
    let mut again = fitted;
    let aspect = f64::from(bounds.size.width / bounds.size.height);
    again.fit(&viewing(&pane, cx, |viewing| viewing.scene.bounds), aspect);
    assert_eq!(fitted, again);
}

/// Red and green in turn, without an end.
fn blinking() -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut encoder = image::codecs::gif::GifEncoder::new(&mut bytes);
    encoder.set_repeat(image::codecs::gif::Repeat::Infinite).unwrap();
    for color in [[255, 0, 0, 255], [0, 255, 0, 255]] {
        let image = image::RgbaImage::from_pixel(16, 16, image::Rgba(color));
        let delay = image::Delay::from_numer_denom_ms(40, 1);
        encoder.encode_frame(image::Frame::from_parts(image, 0, 0, delay)).unwrap();
    }
    drop(encoder);
    bytes
}

#[gpui::test]
fn a_moving_picture_plays_and_is_held(cx: &mut TestAppContext) {
    let Some(_closing) = can_read() else { return };
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("a.gif");
    std::fs::write(&path, blinking()).unwrap();
    let (pane, cx) = open(&path, cx);
    let color = |cx: &mut VisualTestContext| {
        pane.read_with(cx, |pane, cx| {
            pane.picture().map(|view| view.read(cx).pixels().levels[0].rgba[0][0])
        })
    };
    for wanted in [255, 0, 255, 0, 255] {
        until(cx, "it goes on", |cx| color(cx) == Some(wanted));
    }
    cx.simulate_keystrokes("space");
    let held = color(cx);
    for _ in 0..30 {
        std::thread::sleep(std::time::Duration::from_millis(5));
        cx.executor().advance_clock(std::time::Duration::from_millis(50));
        cx.run_until_parked();
        assert_eq!(color(cx), held);
    }
    cx.simulate_keystrokes("space");
    until(cx, "it goes on from there", |cx| color(cx) != held);
}

/// Where less is to move it stands until the person starts it.
#[gpui::test]
fn a_moving_picture_waits_where_less_is_to_move(cx: &mut TestAppContext) {
    let Some(_closing) = can_read() else { return };
    cx.update(|cx| cx.set_reduce_motion(true));
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("a.gif");
    std::fs::write(&path, blinking()).unwrap();
    let (pane, cx) = open(&path, cx);
    let color = |cx: &mut VisualTestContext| {
        pane.read_with(cx, |pane, cx| {
            pane.picture().map(|view| view.read(cx).pixels().levels[0].rgba[0][0])
        })
    };
    until(cx, "it is read", |cx| color(cx).is_some());
    let first = color(cx);
    for _ in 0..30 {
        std::thread::sleep(std::time::Duration::from_millis(5));
        cx.executor().advance_clock(std::time::Duration::from_millis(50));
        cx.run_until_parked();
        assert_eq!(color(cx), first);
    }
    cx.simulate_keystrokes("space");
    until(cx, "it goes on", |cx| color(cx) != first);
}

#[gpui::test]
fn the_keys_of_a_picture(cx: &mut TestAppContext) {
    let Some(_closing) = can_read() else { return };
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("a.png");
    image::RgbaImage::new(3000, 2000).save(&path).unwrap();
    let (pane, cx) = open(&path, cx);
    until(cx, "it is read", |cx| pane.read_with(cx, |pane, _| pane.is_ready()));
    let view = pane.read_with(cx, |pane, _| pane.picture().unwrap().clone());
    let place = |cx: &mut VisualTestContext| view.update(cx, |view, _| *view.place());
    let fitted = place(cx);
    assert!(fitted.is_fitted() && fitted.scale() < 1.0);
    cx.simulate_keystrokes("1");
    assert_eq!(place(cx).scale(), 1.0);
    let corner = place(cx).corner();
    cx.simulate_keystrokes("right down");
    let moved = place(cx).corner();
    assert!(moved[0] < corner[0] && moved[1] < corner[1], "{moved:?} from {corner:?}");
    cx.simulate_keystrokes("= =");
    assert!((place(cx).scale() - 1.5625).abs() < 1e-9);
    cx.simulate_keystrokes("f");
    assert_eq!(place(cx), fitted);
}
