//! What is an answer, and what is none.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, SystemTime};

use gpui::{
    Entity, FocusHandle, IntoElement, Modifiers, MouseButton, Pixels, Render, ScrollDelta,
    ScrollEvent, TestAppContext, VisualTestContext, Window, div, hsla, point, prelude::*, px, size,
};
use overterm_bridge::{AnswerError, Kind, Question, Reply, Request};
use overterm_window::{ChromeTheme, Tone};

use super::*;

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod pictures;

fn theme(is_dark: bool) -> ChromeTheme {
    let (ground, text) = (Tone(0.086, 0.09, 0.102), Tone(0.922, 0.922, 0.941));
    if is_dark { ChromeTheme::of(ground, text) } else { ChromeTheme::of(Tone::WHITE, ground) }
}

fn look(is_dark: bool, behind: usize) -> Look {
    Look {
        theme: theme(is_dark),
        waiting: hsla(0.1, 1.0, 0.52, 1.0),
        grave: hsla(0.0, 0.7, 0.55, 1.0),
        letters: "JetBrains Mono".into(),
        behind,
    }
}

fn request(question: Question) -> Request {
    Request {
        id: 7,
        pane: "one".into(),
        tool: "docker_action",
        asker: "api — Claude".into(),
        question,
        asked: SystemTime::UNIX_EPOCH,
    }
}

fn restart() -> Question {
    Question::new("Restart a container?", "docker restart web", "Restart")
}

/// A pane that the card lies over. Something else has the keyboard, as its terminal.
struct Pane {
    card: Entity<Card>,
    is_shown: bool,
    left: Pixels,
    terminal: FocusHandle,
}

impl Render for Pane {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        let card = div().absolute().left(self.left).top(px(20.0)).w(px(460.0));
        let card = self.is_shown.then(|| card.child(self.card.clone()));
        div().size_full().relative().track_focus(&self.terminal).children(card)
    }
}

struct Stage<'a> {
    pane: Entity<Pane>,
    card: Entity<Card>,
    said: Rc<RefCell<Vec<CardEvent>>>,
    cx: &'a mut VisualTestContext,
}

const NO: &str = "answer-0";
const YES: &str = "answer-1";

impl<'a> Stage<'a> {
    fn new(question: Question, cx: &'a mut TestAppContext) -> Self {
        let (pane, cx) = cx.add_window_view(|window, cx| {
            let card = cx.new(|cx| Card::new(request(question), |_| look(true, 0), cx));
            let terminal = cx.focus_handle();
            terminal.focus(window, cx);
            Pane { card, is_shown: true, left: px(20.0), terminal }
        });
        cx.simulate_resize(size(px(700.0), px(600.0)));
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        let card = pane.read_with(cx, |it, _| it.card.clone());
        let said = Rc::<RefCell<Vec<CardEvent>>>::default();
        let hears = said.clone();
        cx.update(|_, cx| {
            cx.subscribe(&card, move |_, event, _| hears.borrow_mut().push(event.clone())).detach();
        });
        Self { pane, card, said, cx }
    }

    fn passes(&mut self, time: Duration) {
        self.cx.executor().advance_clock(time);
        self.cx.run_until_parked();
    }

    /// As it is after the person has looked at it.
    fn is_seen(&mut self) {
        self.passes(MOMENT);
    }

    fn at(&mut self, button: &'static str) -> gpui::Point<Pixels> {
        self.cx.debug_bounds(button).unwrap_or_else(|| panic!("no {button}")).center()
    }

    /// What a click there says.
    fn clicks(&mut self, button: &'static str) -> Vec<CardEvent> {
        let at = self.at(button);
        self.cx.simulate_click(at, Modifiers::none());
        self.said()
    }

    fn said(&mut self) -> Vec<CardEvent> {
        std::mem::take(&mut *self.said.borrow_mut())
    }

    fn changes(&mut self, change: impl FnOnce(&mut Pane)) {
        self.pane.update(self.cx, |it, cx| {
            change(it);
            cx.notify();
        });
        self.cx.run_until_parked();
    }
}

fn pressed(reply: Reply) -> Vec<CardEvent> {
    vec![CardEvent::Pressed(reply)]
}

fn yes() -> Reply {
    Reply::Yes(String::new())
}

#[gpui::test]
fn a_press_counts_once_the_question_was_in_sight_for_a_moment(cx: &mut TestAppContext) {
    let mut stage = Stage::new(restart(), cx);
    // Somebody was about to click what was there before.
    assert_eq!(stage.clicks(YES), []);
    assert_eq!(stage.clicks(NO), []);
    stage.passes(MOMENT - Duration::from_millis(1));
    assert_eq!(stage.clicks(YES), []);
    stage.passes(Duration::from_millis(1));
    assert_eq!(stage.clicks(YES), pressed(yes()));
    assert_eq!(stage.clicks(NO), pressed(Reply::No));
}

/// The pointer went down a moment too early, and was held.
#[gpui::test]
fn a_press_that_began_too_early_is_none(cx: &mut TestAppContext) {
    let mut stage = Stage::new(restart(), cx);
    let at = stage.at(YES);
    stage.cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
    stage.is_seen();
    stage.cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
    assert_eq!(stage.said(), []);
    // Down on the one and up on the other is no press either.
    let no = stage.at(NO);
    stage.cx.simulate_mouse_down(no, MouseButton::Left, Modifiers::none());
    stage.cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
    assert_eq!(stage.said(), []);
    assert_eq!(stage.clicks(YES), pressed(yes()));
}

#[gpui::test]
fn the_moment_begins_anew_where_it_moved_or_came_back(cx: &mut TestAppContext) {
    let mut stage = Stage::new(restart(), cx);
    stage.is_seen();
    // A sidebar opened beside it.
    stage.changes(|it| it.left = px(120.0));
    assert_eq!(stage.clicks(YES), []);
    stage.is_seen();
    assert_eq!(stage.clicks(YES), pressed(yes()));
    // Another tab was in front for a moment.
    stage.changes(|it| it.is_shown = false);
    stage.changes(|it| it.is_shown = true);
    assert_eq!(stage.clicks(YES), []);
    stage.is_seen();
    assert_eq!(stage.clicks(YES), pressed(yes()));
    // Drawn again where it is, it is the same.
    stage.changes(|_| {});
    assert_eq!(stage.clicks(YES), pressed(yes()));
}

/// The click that brings the window to the front is none for what is in it.
#[gpui::test]
fn the_moment_begins_as_the_window_comes_to_the_front(cx: &mut TestAppContext) {
    let mut stage = Stage::new(restart(), cx);
    stage.is_seen();
    stage.cx.deactivate_window();
    stage.is_seen();
    assert_eq!(stage.clicks(YES), [], "behind another");
    stage.cx.update(|window, _| window.activate_window());
    stage.cx.run_until_parked();
    assert_eq!(stage.clicks(YES), []);
    stage.is_seen();
    assert_eq!(stage.clicks(YES), pressed(yes()));
}

#[gpui::test]
fn a_question_that_is_cut_off_takes_no_answer(cx: &mut TestAppContext) {
    let mut stage = Stage::new(restart(), cx);
    stage.changes(|it| it.left = px(-30.0));
    stage.is_seen();
    assert_eq!(stage.clicks(YES), []);
    stage.changes(|it| it.left = px(0.0));
    stage.is_seen();
    assert_eq!(stage.clicks(YES), pressed(yes()));
}

/// Who types goes on typing into the terminal, Return too.
#[gpui::test]
fn it_never_takes_the_keyboard(cx: &mut TestAppContext) {
    let mut stage = Stage::new(restart(), cx);
    stage.is_seen();
    let has_it = |stage: &mut Stage| {
        let terminal = stage.pane.read_with(stage.cx, |it, _| it.terminal.clone());
        stage.cx.update(|window, _| terminal.is_focused(window))
    };
    assert!(has_it(&mut stage));
    stage.cx.simulate_keystrokes("enter space y escape");
    assert_eq!(stage.said(), []);
    let detail = stage.at("detail");
    stage.cx.simulate_click(detail, Modifiers::none());
    assert!(has_it(&mut stage), "nor by a click on it");
}

/// What is below isn't read, and a yes would be one to something nobody saw.
#[gpui::test]
fn a_yes_needs_the_end_of_the_question(cx: &mut TestAppContext) {
    let lines: Vec<String> = (1..=60).map(|it| format!("  line {it}")).collect();
    let mut stage = Stage::new(Question::new("Apply it?", lines.join("\n"), "Apply"), cx);
    stage.is_seen();
    assert_eq!(stage.clicks(YES), []);
    assert_eq!(stage.clicks(NO), pressed(Reply::No), "a no needs nothing");
    let at = stage.at("detail");
    let scrolls = |stage: &mut Stage, by: f32| {
        let delta = ScrollDelta::Pixels(point(px(0.0), px(by)));
        stage.cx.simulate_event(ScrollEvent { position: at, delta, ..Default::default() });
        stage.is_seen();
    };
    scrolls(&mut stage, -200.0);
    assert_eq!(stage.clicks(YES), []);
    scrolls(&mut stage, -5000.0);
    assert_eq!(stage.clicks(YES), pressed(yes()));
    // Read is read.
    scrolls(&mut stage, 5000.0);
    assert_eq!(stage.clicks(YES), pressed(yes()));
}

#[gpui::test]
fn each_way_to_say_yes_is_its_own(cx: &mut TestAppContext) {
    let mut question = Question::new("Which database?", "", "Staging");
    question.kind = Kind::Question;
    question.choices = vec!["Local".into(), "None".into()];
    question.words = Some("Which one may I use for the tests?".into());
    let mut stage = Stage::new(question, cx);
    stage.is_seen();
    assert_eq!(stage.clicks(YES), pressed(yes()));
    assert_eq!(stage.clicks("answer-2"), pressed(Reply::Choice(0)));
    assert_eq!(stage.clicks("answer-3"), pressed(Reply::Choice(1)));
}

#[gpui::test]
fn a_name_is_typed_and_handed_on_as_it_is(cx: &mut TestAppContext) {
    let mut stage = Stage::new(restart().typed("prod"), cx);
    stage.is_seen();
    assert_eq!(stage.clicks(YES), [], "nothing was typed");
    // A click into it is the one thing here that takes the keyboard.
    let name = stage.card.read_with(stage.cx, |it, _| it.name.clone().unwrap());
    let field = name.read_with(stage.cx, |it, _| it.bounds()).expect("it is drawn").center();
    stage.cx.simulate_click(field, Modifiers::none());
    stage.cx.simulate_input("prd");
    stage.cx.simulate_keystrokes("enter");
    assert_eq!(stage.said(), [], "Return is no yes");
    stage.is_seen();
    assert_eq!(stage.clicks(YES), pressed(Reply::Yes("prd".into())), "the bridge compares it");
    stage.card.update(stage.cx, |it, cx| it.refused(AnswerError::NotTheName, cx));
    let refused = |stage: &mut Stage| stage.card.read_with(stage.cx, |it, _| it.refused);
    assert_eq!(refused(&mut stage), Some(AnswerError::NotTheName));
    stage.cx.simulate_input("d");
    assert_eq!(refused(&mut stage), None);
    stage.cx.simulate_keystrokes("escape");
    assert_eq!(stage.said(), [CardEvent::Left]);
}
