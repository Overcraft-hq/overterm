//! What is sent of it, and where to.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    Entity, IntoElement, Modifiers, Render, TestAppContext, VisualTestContext, Window, div,
    prelude::*, px, size,
};
use overterm_agents::brief::{Came, Part};
use overterm_window::Tone;

use super::*;

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod pictures;

/// Laid out as the window does it.
struct Under(Entity<AskAgent>);

impl Render for Under {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        div().size_full().flex().items_center().justify_center().child(self.0.clone())
    }
}

type Said = Rc<RefCell<Vec<Option<(String, Goes, bool)>>>>;

fn target(asks: bool) -> Target {
    let is = if asks { "Claude, asks you something" } else { "Claude" };
    Target { pane: PaneId::new(), name: "api".into(), is: is.into(), asks, is_elsewhere: false }
}

fn news() -> Vec<Agent> {
    vec![Agent::Claude, Agent::Codex]
}

fn open(
    brief: Brief,
    targets: Vec<Target>,
    cx: &mut TestAppContext,
) -> (Entity<AskAgent>, Said, &mut VisualTestContext) {
    let theme = ChromeTheme::of(Tone(0.086, 0.09, 0.102), Tone(0.922, 0.922, 0.941));
    let (under, cx) = cx.add_window_view(|_, cx| {
        Under(cx.new(|cx| AskAgent::new(brief, targets, news(), theme, cx)))
    });
    cx.simulate_resize(size(px(800.0), px(700.0)));
    let sheet = under.read_with(cx, |it, _| it.0.clone());
    let said = Said::default();
    cx.update(|window, cx| {
        let hears = said.clone();
        cx.subscribe(&sheet, move |_, event, _| {
            hears.borrow_mut().push(match event {
                AskEvent::Closed => None,
                AskEvent::Sends { text, goes, stays } => Some((text.clone(), *goes, *stays)),
                AskEvent::Copies(text) => Some((text.clone(), Goes::New(Agent::Opencode), false)),
                AskEvent::Said(..) => return,
            });
        })
        .detach();
        window.activate_window();
        let focus = sheet.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
    });
    cx.run_until_parked();
    (sheet, said, cx)
}

fn press(selector: &'static str, cx: &mut VisualTestContext) {
    let at = cx.debug_bounds(selector).unwrap_or_else(|| panic!("no {selector}")).center();
    cx.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
}

fn brief() -> Brief {
    let came = Came { line: "make".into(), exit: Some(2) };
    let mut brief = Brief::selected("error: x\npassword=hunter22hunter", Some(came));
    brief.parts = vec![Part::new("Its log", "the log")];
    brief
}

#[gpui::test]
fn what_is_ticked_is_sent(cx: &mut TestAppContext) {
    let both = vec![target(true), target(false)];
    let second = Goes::To(both[1].pane);
    let (sheet, said, cx) = open(brief(), both, cx);
    // One that asks something takes no words.
    assert_eq!(sheet.read_with(cx, |it, _| it.goes()), second);
    press("to 1", cx);
    assert_eq!(sheet.read_with(cx, |it, _| it.goes()), second);
    assert!(cx.debug_bounds("what is sent").is_none());
    press("shows", cx);
    assert!(cx.debug_bounds("what is sent").is_some());
    press("part 1", cx);
    press("exit", cx);
    press("stays", cx);
    press("question", cx);
    cx.simulate_input("Why?");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let sent = said.take().pop().unwrap().unwrap();
    assert!(sent.0.starts_with("Why?\n\n$ make\n\nerror: x\npassword="), "{}", sent.0);
    assert!(!sent.0.contains("hunter22") && !sent.0.contains("the log"));
    assert_eq!((sent.1, sent.2), (second, true));
}

#[gpui::test]
fn a_credential_goes_once_the_person_says_so(cx: &mut TestAppContext) {
    let (_, said, cx) = open(brief(), Vec::new(), cx);
    press("send", cx);
    press("unmasked", cx);
    press("send", cx);
    let sent: Vec<_> = said.take().into_iter().flatten().collect();
    assert!(!sent[0].0.contains("hunter22hunter") && sent[1].0.contains("hunter22hunter"));
    // Nobody is there: it goes to a new one, and he doesn't stay here.
    assert!(sent.iter().all(|it| (it.1, it.2) == (Goes::New(Agent::Claude), false)));
}

#[gpui::test]
fn what_a_page_put_together_is_shown_from_the_start(cx: &mut TestAppContext) {
    let made = Brief {
        text: "The pod restarts.".into(),
        question: "Why does api fail?".into(),
        is_made: true,
        ..Brief::default()
    };
    let (_, said, cx) = open(made, Vec::new(), cx);
    assert!(cx.debug_bounds("what is sent").is_some());
    cx.simulate_keystrokes("enter");
    let sent = said.take().pop().unwrap().unwrap().0;
    assert_eq!(sent, "Why does api fail?\n\nThe pod restarts.");
    cx.simulate_keystrokes("escape");
    assert_eq!(said.take(), [None]);
}

#[gpui::test]
fn a_question_that_is_too_long_stays(cx: &mut TestAppContext) {
    let long = Brief { question: "why ".repeat(MOST), text: "x".into(), ..Brief::default() };
    let (_, said, cx) = open(long, Vec::new(), cx);
    press("send", cx);
    cx.simulate_keystrokes("enter");
    assert!(said.borrow().is_empty());
}

/// One that works in another checkout knows nothing of this one.
#[gpui::test]
fn one_elsewhere_is_asked_only_by_the_persons_word(cx: &mut TestAppContext) {
    let there = Target { is_elsewhere: true, ..target(false) };
    let pane = there.pane;
    let made = Brief {
        text: "x".into(),
        parts: vec![Part::new("Its log", "the log")],
        elsewhere: Some("less".into()),
        is_made: true,
        ..Brief::default()
    };
    let (sheet, said, cx) = open(made, vec![there], cx);
    assert!(cx.debug_bounds("part 1").is_some());
    let goes = |cx: &VisualTestContext| sheet.read_with(cx, |it, _| it.goes());
    assert_eq!(goes(cx), Goes::New(Agent::Claude));
    // Its program isn't found: the next one is started, but the person may say otherwise.
    sheet.update(cx, |it, cx| it.is_missing(Agent::Claude, cx));
    cx.run_until_parked();
    assert_eq!(goes(cx), Goes::New(Agent::Codex));
    press("to a new one", cx);
    assert_eq!(goes(cx), Goes::New(Agent::Claude));
    press("to 1", cx);
    assert_eq!(goes(cx), Goes::To(pane));
    assert!(cx.debug_bounds("part 1").is_none());
    // What the person chose stays.
    sheet.update(cx, |it, cx| it.is_missing(Agent::Codex, cx));
    assert_eq!(goes(cx), Goes::To(pane));
    press("copy what is sent", cx);
    assert_eq!(said.take().pop().unwrap().unwrap().0, "less");
    press("to a new one", cx);
    press("copy what is sent", cx);
    assert_eq!(said.take().pop().unwrap().unwrap().0, "x\n\nthe log");
}
