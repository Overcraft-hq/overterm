//! A view over the whole window, and what is behind it meanwhile.

use gpui::{App, Entity, TestAppContext, Window, div, prelude::*, px};
use overterm_field::Field;

use super::support::Stage;
use crate::commands::NewTab;

struct Asks(Entity<Field>);

impl Render for Asks {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        div().w(px(300.0)).h(px(60.0)).child(self.0.clone())
    }
}

#[gpui::test]
fn nothing_behind_it_hears_a_key(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    let tab = stage.ids()[0];
    let pane = stage.pane(tab);
    let field = stage.cx.update(|_, cx: &mut App| cx.new(|cx| Field::new("", cx)));
    let (view, first) = stage.cx.update(|_, cx| {
        let first = gpui::Focusable::focus_handle(field.read(cx), cx);
        (cx.new(|_| Asks(field.clone())), first)
    });
    stage.update(|it, window, cx| it.show_sheet(view, first.clone(), window, cx));
    stage.cx.run_until_parked();
    let written = |stage: &mut Stage| stage.cx.update(|_, cx| pane.read(cx).written().len());
    let before = written(&mut stage);
    let typed = |stage: &mut Stage| field.read_with(&stage.cx, |it, _| it.text().to_owned());
    stage.cx.simulate_input("a");
    assert_eq!(typed(&mut stage), "a");
    // A command of the window's is none of the sheet's.
    stage.cx.dispatch_action(NewTab);
    assert_eq!(stage.ids().len(), 1);
    // A tab that comes to the front has the keyboard no longer than a moment.
    stage.update(|it, window, cx| it.focus_front(window, cx));
    stage.cx.run_until_parked();
    stage.cx.simulate_input("b");
    assert_eq!(typed(&mut stage), "ab");
    assert_eq!(written(&mut stage), before);
    stage.update(|it, window, cx| it.hide_sheet(window, cx));
    stage.cx.run_until_parked();
    assert!(stage.read(|it, _| !it.has_sheet()));
    stage.cx.simulate_input("c");
    assert_eq!(typed(&mut stage), "ab");
    assert!(written(&mut stage) > before, "the terminal has it back");
}

/// What can't be undone may be asked while something is filled in: it is answered first.
#[gpui::test]
fn a_question_over_it_has_the_keyboard(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    let field = stage.cx.update(|_, cx: &mut App| cx.new(|cx| Field::new("", cx)));
    let (view, first) = stage.cx.update(|_, cx| {
        let first = gpui::Focusable::focus_handle(field.read(cx), cx);
        (cx.new(|_| Asks(field.clone())), first)
    });
    stage.update(|it, window, cx| it.show_sheet(view, first, window, cx));
    stage.cx.run_until_parked();
    let asks = crate::Confirmation {
        title: "Stop “vite”?".into(),
        button: "Stop".into(),
        ..crate::Confirmation::default()
    };
    stage.update(|it, window, cx| it.confirm(asks, |_, _, _| (), window, cx));
    for _ in 0..3 {
        stage.cx.update(|window, _| window.refresh());
        stage.cx.run_until_parked();
    }
    stage.cx.simulate_input("a");
    assert_eq!(field.read_with(&stage.cx, |it, _| it.text().to_owned()), "");
    stage.cx.simulate_keystrokes("escape");
    stage.cx.run_until_parked();
    assert!(stage.read(|it, cx| it.confirmation(cx).is_none() && it.has_sheet()));
    stage.cx.simulate_input("b");
    assert_eq!(field.read_with(&stage.cx, |it, _| it.text().to_owned()), "b");
}
