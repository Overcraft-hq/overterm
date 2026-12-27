//! What is asked in the window's corner.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{Modifiers, TestAppContext, point, px};
use overterm_layout::Rect;

use super::support::Stage;
use crate::{Corner, Question};

type Heard = Rc<RefCell<Vec<Option<usize>>>>;

fn ask(stage: &mut Stage, words: &str) -> Heard {
    let (heard, words) = (Heard::default(), words.to_owned());
    let hears = heard.clone();
    stage.update(|it, window, cx| {
        let answers = vec!["Keep".into(), "Take Back".into()];
        let question = Question { title: "Changed".into(), words: words.into(), answers };
        it.ask_corner(question, move |_, it, _, _| hears.borrow_mut().push(it), window, cx);
    });
    heard
}

fn place(stage: &mut Stage) -> Option<Rect> {
    for _ in 0..3 {
        stage.cx.update(|window, _| window.refresh());
        stage.cx.run_until_parked();
    }
    stage.read(|it, _| it.asked.as_ref().and_then(|it| it.place()))
}

fn press(stage: &mut Stage, answer: &'static str) {
    place(stage);
    let at = stage.cx.debug_bounds(answer).unwrap_or_else(|| panic!("no {answer}"));
    stage.cx.simulate_click(at.center(), Modifiers::none());
    stage.cx.run_until_parked();
}

fn overlap(one: Rect, other: Rect) -> bool {
    one.y < other.y + other.height && other.y < one.y + one.height
}

#[gpui::test]
fn it_stands_until_it_is_answered(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    let id = stage.ids()[0];
    let pane = stage.pane(id);
    let heard = ask(&mut stage, "May that be?");
    stage.cx.executor().advance_clock(Duration::from_secs(3600));
    // A notice lies beside it.
    stage.update(|it, window, cx| {
        let corner = Corner { title: "api".into(), words: "one".into(), open: None };
        it.show_corner(corner, |_, _, _| (), window, cx);
    });
    let question = place(&mut stage).expect("it is there still");
    let notice = stage.read(|it, _| it.corner_place()).unwrap();
    assert!(!overlap(question, notice), "{question:?} {notice:?}");
    // Nor over where somebody types, who has the keyboard.
    let typed = stage.cx.update(|_, cx| pane.read(cx).typing_places(cx));
    assert!(!typed.is_empty());
    for at in typed {
        let (top, bottom): (f32, f32) = (at.top().into(), at.bottom().into());
        assert!(bottom <= question.y || top >= question.y + question.height, "{at:?}");
    }
    stage.cx.simulate_keystrokes("a");
    assert!(stage.cx.update(|_, cx| pane.read(cx).written().ends_with(b"a")));
    // On its words nothing happens.
    stage.click(point(px(question.x + 60.0), px(question.y + 20.0)));
    assert!(heard.borrow().is_empty());
    press(&mut stage, "Take Back");
    assert_eq!((heard.take(), place(&mut stage)), (vec![Some(1)], None));
    stage.cx.simulate_keystrokes("b");
    assert!(stage.cx.update(|_, cx| pane.read(cx).written().ends_with(b"b")));
}

#[gpui::test]
fn it_can_be_set_aside_or_taken_back(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    let heard = ask(&mut stage, "One?");
    let at = place(&mut stage).unwrap();
    stage.click(point(px(at.x + at.width - 21.0), px(at.y + 19.0)));
    assert_eq!((heard.take(), place(&mut stage)), (vec![None], None));
    // Another in its place, whose asker alone hears of the answer.
    let (first, second) = (ask(&mut stage, "Two?"), ask(&mut stage, "Three?"));
    assert_eq!(stage.read(|it, _| it.question().unwrap().words.clone()), "Three?");
    press(&mut stage, "Keep");
    assert_eq!((first.take(), second.take()), (vec![], vec![Some(0)]));
    let heard = ask(&mut stage, "Four?");
    stage.update(|it, window, cx| it.take_question_back(window, cx));
    assert_eq!((heard.take(), place(&mut stage)), (vec![], None));
}

/// All of the words are there, whatever that takes.
#[gpui::test]
fn it_is_as_high_as_its_words(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    ask(&mut stage, "One?");
    let low = place(&mut stage).unwrap().height;
    ask(&mut stage, &"kubernetes.contexts: a name was added\n".repeat(8));
    let high = place(&mut stage).unwrap().height;
    assert!(high > low + 7.0 * 17.0 - 1.0, "{low} {high}");
}
