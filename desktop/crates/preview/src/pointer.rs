//! What the mouse and the trackpad say over something that is moved and
//! zoomed: a model and a picture alike.

use gpui::{
    App, Bounds, Context, CursorStyle, DispatchPhase, Entity, Hitbox, HitboxBehavior, IntoElement,
    Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PinchEvent, Pixels,
    Point, ScrollDelta, ScrollEvent, Styled as _, Window, canvas, point, px,
};

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Gesture {
    /// A button went down: the keyboard is wanted here.
    Press,
    /// Pressed and let go in one place.
    Click(Point<Pixels>),
    DoubleClick,
    /// Dragged by so much, with the main button alone.
    Drag(Point<Pixels>),
    /// Dragged with another button or with shift, or scrolled by two fingers.
    Move(Point<Pixels>),
    /// So much larger, with what is at this place staying there.
    Zoom(f64, Point<Pixels>),
}

/// Further than this from where it was pressed, it is a drag.
const DRAG: Pixels = px(3.);

#[derive(Debug, Default)]
pub(crate) struct Pointer {
    held: Option<Held>,
}

#[derive(Debug)]
struct Held {
    button: MouseButton,
    from: Point<Pixels>,
    last: Point<Pixels>,
    is_drag: bool,
    clicks: usize,
}

impl Pointer {
    pub fn is_dragging(&self) -> bool {
        self.held.as_ref().is_some_and(|held| held.is_drag)
    }

    fn down(&mut self, event: &MouseDownEvent) -> Option<Gesture> {
        // A second button while one is held is an accident.
        if self.held.is_none() {
            let (at, clicks) = (event.position, event.click_count);
            self.held =
                Some(Held { button: event.button, from: at, last: at, is_drag: false, clicks });
        }
        Some(Gesture::Press)
    }

    fn moved(&mut self, event: &MouseMoveEvent) -> Option<Gesture> {
        let held = self.held.as_mut()?;
        if event.pressed_button != Some(held.button) {
            // It was let go where nobody told us.
            self.held = None;
            return None;
        }
        if !held.is_drag {
            let off = event.position - held.from;
            if off.x.abs().max(off.y.abs()) < DRAG {
                return None;
            }
            held.is_drag = true;
        }
        let by = event.position - held.last;
        held.last = event.position;
        let moves = held.button != MouseButton::Left || event.modifiers.shift;
        Some(if moves { Gesture::Move(by) } else { Gesture::Drag(by) })
    }

    fn up(&mut self, event: &MouseUpEvent) -> Option<Gesture> {
        let held = self.held.take_if(|held| held.button == event.button)?;
        if held.is_drag || held.button != MouseButton::Left {
            return None;
        }
        // The second click only: a third does nothing more.
        match held.clicks {
            1 => Some(Gesture::Click(event.position)),
            2 => Some(Gesture::DoubleClick),
            _ => None,
        }
    }
}

/// Two fingers move it, or zoom with the key that makes a scroll a zoom
/// elsewhere; a wheel has nothing to say but how near.
fn scrolled(delta: ScrollDelta, modifiers: Modifiers, at: Point<Pixels>) -> Option<Gesture> {
    let zooms = modifiers.platform || modifiers.control || modifiers.alt;
    match delta {
        ScrollDelta::Pixels(by) if zooms => {
            Some(Gesture::Zoom((f64::from(by.y) * 0.01).clamp(-1.0, 1.0).exp(), at))
        }
        ScrollDelta::Pixels(by) => Some(Gesture::Move(by)),
        ScrollDelta::Lines(by) if modifiers.shift => {
            // Some systems turn a shifted wheel sideways themselves.
            let by = if by.x == 0.0 { by.y } else { by.x };
            Some(Gesture::Move(point(px(by * 30.0), px(0.0))))
        }
        ScrollDelta::Lines(by) if by.y != 0.0 => {
            Some(Gesture::Zoom((f64::from(by.y) * 0.12).clamp(-1.0, 1.0).exp(), at))
        }
        ScrollDelta::Lines(by) => Some(Gesture::Move(point(px(by.x * 30.0), px(0.0)))),
    }
}

/// A view that is moved with the pointer.
pub(crate) trait Moved: Sized + 'static {
    fn pointer(&mut self) -> &mut Pointer;
    fn gesture(
        &mut self,
        gesture: Gesture,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    );
}

/// The place where it is: laid over what it moves, as large as what it is in.
pub(crate) fn area<V: Moved>(view: Entity<V>, cursor: CursorStyle) -> impl IntoElement {
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds, over, window, _| {
            window.set_cursor_style(cursor, &over);
            listen(&view, bounds, &over, window);
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}

fn listen<V: Moved>(view: &Entity<V>, bounds: Bounds<Pixels>, over: &Hitbox, window: &mut Window) {
    let tell = move |view: &Entity<V>, gesture, window: &mut Window, cx: &mut App| {
        if let Some(gesture) = gesture {
            view.update(cx, |view, cx| view.gesture(gesture, bounds, window, cx));
        }
    };
    let (own, hitbox) = (view.clone(), over.clone());
    window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
        if phase == DispatchPhase::Bubble && hitbox.is_hovered(window) {
            let gesture = own.update(cx, |view, _| view.pointer().down(event));
            tell(&own, gesture, window, cx);
            cx.stop_propagation();
        }
    });
    // Wherever it goes while the button is held.
    let own = view.clone();
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
        if phase == DispatchPhase::Bubble {
            let gesture = own.update(cx, |view, _| view.pointer().moved(event));
            tell(&own, gesture, window, cx);
        }
    });
    let own = view.clone();
    window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
        if phase == DispatchPhase::Bubble {
            let gesture = own.update(cx, |view, _| view.pointer().up(event));
            tell(&own, gesture, window, cx);
        }
    });
    let (own, hitbox) = (view.clone(), over.clone());
    window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
        if phase == DispatchPhase::Bubble && hitbox.should_handle_scroll(window) {
            tell(&own, scrolled(event.delta, event.modifiers, event.position), window, cx);
            cx.stop_propagation();
        }
    });
    let (own, hitbox) = (view.clone(), over.clone());
    window.on_mouse_event(move |event: &PinchEvent, phase, window, cx| {
        if phase == DispatchPhase::Bubble && hitbox.is_hovered(window) {
            let factor = (1.0 + f64::from(event.delta)).clamp(0.5, 2.0);
            tell(&own, Some(Gesture::Zoom(factor, event.position)), window, cx);
            cx.stop_propagation();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f32, y: f32) -> Point<Pixels> {
        point(px(x), px(y))
    }

    fn down(button: MouseButton, clicks: usize) -> MouseDownEvent {
        let position = at(10., 10.);
        MouseDownEvent { button, position, click_count: clicks, ..Default::default() }
    }

    fn moved(button: Option<MouseButton>, to: Point<Pixels>, shift: bool) -> MouseMoveEvent {
        let modifiers = Modifiers { shift, ..Default::default() };
        MouseMoveEvent { position: to, pressed_button: button, modifiers }
    }

    fn up(button: MouseButton, to: Point<Pixels>) -> MouseUpEvent {
        MouseUpEvent { button, position: to, ..Default::default() }
    }

    #[test]
    fn a_press_that_stays_is_a_click_and_one_that_goes_is_a_drag() {
        const LEFT: MouseButton = MouseButton::Left;
        let mut pointer = Pointer::default();
        assert_eq!(pointer.down(&down(LEFT, 1)), Some(Gesture::Press));
        assert_eq!(pointer.moved(&moved(Some(LEFT), at(11., 11.), false)), None);
        assert_eq!(pointer.up(&up(LEFT, at(11., 11.))), Some(Gesture::Click(at(11., 11.))));
        pointer.down(&down(LEFT, 2));
        assert_eq!(pointer.up(&up(LEFT, at(10., 10.))), Some(Gesture::DoubleClick));

        pointer.down(&down(LEFT, 1));
        // The first move makes up for what was waited for.
        let drag = pointer.moved(&moved(Some(LEFT), at(20., 10.), false));
        assert_eq!(drag, Some(Gesture::Drag(at(10., 0.))));
        assert!(pointer.is_dragging());
        let shifted = pointer.moved(&moved(Some(LEFT), at(20., 15.), true));
        assert_eq!(shifted, Some(Gesture::Move(at(0., 5.))));
        assert_eq!(pointer.up(&up(LEFT, at(20., 15.))), None);
        assert!(!pointer.is_dragging());
    }

    #[test]
    fn the_other_buttons_move_it() {
        for button in [MouseButton::Right, MouseButton::Middle] {
            let mut pointer = Pointer::default();
            pointer.down(&down(button, 1));
            let gesture = pointer.moved(&moved(Some(button), at(10., 30.), false));
            assert_eq!(gesture, Some(Gesture::Move(at(0., 20.))));
            assert_eq!(pointer.up(&up(button, at(10., 30.))), None);
        }
    }

    #[test]
    fn a_button_let_go_outside_of_the_window_ends_the_drag() {
        let mut pointer = Pointer::default();
        pointer.down(&down(MouseButton::Left, 1));
        assert_eq!(pointer.moved(&moved(None, at(90., 90.), false)), None);
        assert_eq!(pointer.moved(&moved(Some(MouseButton::Left), at(95., 95.), false)), None);
    }

    #[test]
    fn fingers_move_and_a_wheel_zooms() {
        let (none, here) = (Modifiers::default(), at(5., 5.));
        let fingers = ScrollDelta::Pixels(at(4., -8.));
        assert_eq!(scrolled(fingers, none, here), Some(Gesture::Move(at(4., -8.))));
        let zoom = |delta, modifiers| match scrolled(delta, modifiers, here) {
            Some(Gesture::Zoom(factor, at)) => {
                assert_eq!(at, here);
                factor
            }
            other => panic!("{other:?}"),
        };
        for modifiers in [
            Modifiers { platform: true, ..none },
            Modifiers { alt: true, ..none },
            Modifiers { control: true, ..none },
        ] {
            assert!(zoom(fingers, modifiers) < 1.0);
        }
        let line = |y| ScrollDelta::Lines(point(0.0, y));
        assert!((zoom(line(1.0), none) - 0.12f64.exp()).abs() < 1e-6);
        assert!((zoom(line(1.0), none) * zoom(line(-1.0), none) - 1.0).abs() < 1e-6);
        // Whatever a wheel says at once, it stays a step.
        assert!(zoom(line(900.0), none) < 3.0);
    }
}
