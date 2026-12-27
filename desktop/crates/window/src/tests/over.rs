//! What somebody lays over a pane to ask something about it.

use gpui::{
    AnyView, App, Entity, FocusHandle, MouseButton, TestAppContext, Window, div, point, prelude::*,
    px,
};
use overterm_layout::{Direction, PaneId};

use super::support::{Scripted, Stage};
use crate::commands::MoveTabOut;
use crate::{Corner, window_of};

/// Taller than any pane if there is room, with a button at its top.
struct Card {
    height: f32,
    button: FocusHandle,
    pressed: usize,
}

impl Render for Card {
    fn render(&mut self, _: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        let press = cx.listener(|this, _, _, _| this.pressed += 1);
        let button = div().id("yes").track_focus(&self.button).w(px(60.0)).h(px(20.0));
        let button = button.on_mouse_up(MouseButton::Left, press);
        div().w(px(200.0)).h(px(self.height)).child(button)
    }
}

fn card(height: f32, stage: &mut Stage) -> Entity<Card> {
    let made = |cx: &mut App| cx.new(|cx| Card { height, button: cx.focus_handle(), pressed: 0 });
    stage.cx.update(|_, cx| made(cx))
}

fn show(stage: &mut Stage, pane: PaneId, view: impl Into<AnyView>) {
    let view = view.into();
    assert!(stage.update(|it, window, cx| it.show_over(pane, view, window, cx)));
    stage.cx.run_until_parked();
}

fn typed(stage: &mut Stage, key: &'static str) -> bool {
    let tab = stage.read(|it, _| it.tabs.selected_id().unwrap());
    let pane = stage.pane(tab);
    stage.cx.simulate_keystrokes(key);
    stage.cx.update(|_, cx| pane.read(cx).written().ends_with(key.as_bytes()))
}

#[gpui::test]
fn it_leaves_the_keyboard_where_it_is(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    let tab = stage.ids()[0];
    let pane = stage.pane_id(tab);
    let view = card(80.0, &mut stage);
    show(&mut stage, pane, view.clone());
    assert!(typed(&mut stage, "a"));
    let place = stage.read(|it, _| it.over_place(pane)).unwrap();
    // On its ground, then on its button.
    stage.click(place.origin + point(px(150.0), px(60.0)));
    assert!(typed(&mut stage, "b"));
    let button = place.origin + point(px(10.0), px(10.0));
    stage.click(button);
    assert_eq!(view.read_with(&stage.cx, |it, _| it.pressed), 1);
    // Whoever goes into it comes back as it goes.
    let focus = view.read_with(&stage.cx, |it, _| it.button.clone());
    stage.cx.update(|window, cx| window.focus(&focus, cx));
    stage.cx.run_until_parked();
    assert!(!typed(&mut stage, "c"));
    stage.update(|it, window, cx| it.hide_over(pane, window, cx));
    stage.cx.run_until_parked();
    assert_eq!(stage.read(|it, _| it.over_place(pane)), None);
    assert!(typed(&mut stage, "d"));
    stage.click(button);
    assert_eq!(view.read_with(&stage.cx, |it, _| it.pressed), 1);
}

/// At the end of the pane that isn't typed into; never larger than the pane;
/// and no notice lies over it.
#[gpui::test]
fn it_has_its_place_in_the_pane(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    let tab = stage.ids()[0];
    let pane = stage.pane_id(tab);
    let area = stage.read(|it, _| it.area.get());
    let shown = |height, stage: &mut Stage| {
        let view = card(height, stage);
        show(stage, pane, view);
        let place = stage.read(|it, _| it.over_place(pane)).unwrap();
        assert!(place.left() >= area.left() && place.right() <= area.right());
        assert!(place.top() >= area.top() + crate::splits::BAR && place.bottom() < area.bottom());
        place
    };
    // A new shell's prompt is in the first row.
    let low = shown(80.0, &mut stage);
    assert!(low.top() > area.center().y);
    stage.feed(tab, &"line\r\n".repeat(60));
    let high = shown(80.0, &mut stage);
    assert!(high.bottom() < area.center().y);
    let all = shown(5_000.0, &mut stage);
    assert!(all.size.height > area.size.height * 0.8);
    stage.update(|it, window, cx| it.hide_over(pane, window, cx));

    // As wide as the window: a notice at the right goes below.
    let view = card(80.0, &mut stage);
    show(&mut stage, pane, view);
    stage.update(|it, window, cx| {
        let corner = Corner { title: "api".into(), words: "words".into(), open: None };
        it.show_corner(corner, |_, _, _| {}, window, cx);
    });
    for _ in 0..2 {
        stage.cx.update(|window, _| window.refresh());
        stage.cx.run_until_parked();
    }
    let over = crate::splits::rect(stage.read(|it, _| it.over_place(pane)).unwrap());
    let corner = stage.read(|it, _| it.corner_place()).unwrap();
    let is_clear = corner.y >= over.y + over.height
        || corner.y + corner.height <= over.y
        || corner.x >= over.x + over.width;
    assert!(is_clear, "{corner:?} {over:?}");
}

/// Into another tab, another window, and away with the pane.
#[gpui::test]
fn it_goes_wherever_the_pane_goes(cx: &mut TestAppContext) {
    let mut first = Stage::new(cx, 3);
    let ids = first.ids();
    let pane = first.pane_id(ids[1]);
    let view = card(80.0, &mut first);
    first.update(|it, window, cx| it.go_to(ids[1], window, cx));
    show(&mut first, pane, view.clone());
    first.update(|it, window, cx| it.split(pane, Some(Direction::Right), window, cx));
    first.cx.run_until_parked();
    let is_there = |stage: &mut Stage| stage.read(|it, _| it.panes[&pane].over.is_some());
    assert!(is_there(&mut first));
    let onto = first.pane_id(ids[2]);
    first.update(|it, window, cx| {
        it.tabs.drop_onto(ids[1], onto, Direction::Left);
        it.go_to(ids[2], window, cx);
    });
    first.cx.run_until_parked();
    assert!(is_there(&mut first));
    first.cx.dispatch_action(MoveTabOut);
    let takes = first.host.takes.borrow_mut().pop().unwrap();
    let mut second = Stage::with(Scripted::colored(true), cx, 0);
    assert!(second.update(|it, window, cx| takes.put_into(it, window, cx)));
    second.cx.run_until_parked();
    assert!(is_there(&mut second));
    let of = |stage: &mut Stage| stage.cx.update(|window, _| window.window_handle());
    let (one, two) = (of(&mut first), of(&mut second));
    assert_eq!(cx.update(|cx| window_of(pane, cx)).map(|it| it.into()), Some(two));
    assert_ne!(one, two);
    // The first window has nothing to do with it any more.
    let other: AnyView = view.clone().into();
    assert!(!first.update(|it, window, cx| it.show_over(pane, other, window, cx)));
    let gone = view.downgrade();
    drop(view);
    second.update(|it, window, cx| it.pane_ended(pane, window, cx));
    cx.run_until_parked();
    cx.update(|_| {});
    assert!(gone.upgrade().is_none());
}
