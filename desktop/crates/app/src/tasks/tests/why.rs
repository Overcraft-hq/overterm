//! An agent that is asked why a run of terraform has failed: by the same made-up one.

use overterm_terraform_view::{Around, Whom};

use super::*;
use crate::terraform::Beside;

const WHY: &str = "terraform plan fails in live. Why?\n\nError: no size\nwhere size = 1";

fn whom(rig: &Rig, checkout: &Path, cx: &mut TestAppContext) -> Vec<Whom> {
    let around = Beside::new(&rig.editing.agents, rig.home.clone());
    let checkout = checkout.canonicalize().unwrap();
    let found = rig.window.update(cx, |it, _, cx| around.whom(it, &checkout, cx)).unwrap();
    let told = std::rc::Rc::new(std::cell::RefCell::new(None));
    let tells = told.clone();
    cx.spawn(async move |_| *tells.borrow_mut() = Some(found.await)).detach();
    until(cx, "whom can be asked", |_| told.borrow().is_some());
    told.take().unwrap()
}

/// Hands it over, as the menu does, and what is said of that.
fn ask(rig: &Rig, whom: &Whom, cx: &mut TestAppContext) -> Option<String> {
    let handle = gpui::AnyWindowHandle::from(rig.window);
    let sent = handle.update(cx, |_, window, cx| (whom.tells)(WHY.into(), window, cx)).unwrap();
    let told = std::rc::Rc::new(std::cell::RefCell::new(None));
    let tells = told.clone();
    cx.spawn(async move |_| *tells.borrow_mut() = Some(sent.await)).detach();
    until(cx, "it is sent, or not", |_| told.borrow().is_some());
    told.take().unwrap().map(|it| it.to_string())
}

fn named(whom: &[Whom], part: &str) -> Option<Whom> {
    whom.iter().find(|it| it.name.contains(part)).cloned()
}

#[gpui::test]
fn one_at_work_there_is_offered_and_never_answered_for(cx: &mut TestAppContext) {
    let rig = Rig::new(cx);
    let shop = rig.shop.clone();
    assert!(named(&whom(&rig, &shop, cx), "Ask in").is_none(), "a shell is no agent");
    std::fs::write(rig.home.join("asks"), "").unwrap();
    std::fs::write(rig.home.join("pastes"), "").unwrap();
    let new = named(&whom(&rig, &shop, cx), "Ask a New Claude Code").expect("it is there");
    let handle = gpui::AnyWindowHandle::from(rig.window);
    // Nobody waits for what comes of it: it asks something first.
    let sent = handle.update(cx, |_, window, cx| (new.tells)(WHY.into(), window, cx)).unwrap();
    let pane = rig.reads(cx, |it| it.front_terminal().unwrap().clone());
    until(cx, "it asks", |cx| pane.read_with(cx, |it, _| it.text().contains("Esc to cancel")));
    until(cx, "it is known for one", |cx| {
        rig.reads(cx, |it| it.pane_of(&pane).is_some_and(|it_is| it.has_agent(it_is)))
    });
    drop(sent);
    let here = named(&whom(&rig, &shop, cx), "Ask in").expect("it works there");
    let why = ask(&rig, &here, cx);
    assert_eq!(why.as_deref(), Some("It asks something else by now. Nothing was pressed."));
    assert!(!pane.read_with(cx, |it, _| it.text().contains("no size")));
    // It is of its own checkout, though another is around it.
    git(&rig.home, &["init", "-q", "-b", "main"]);
    let other = rig.home.join("other");
    std::fs::create_dir(&other).unwrap();
    git(&other, &["init", "-q", "-b", "main"]);
    assert!(named(&whom(&rig, &other, cx), "Ask in").is_none());
}

/// It gets all of it at once, in a tab of its own.
#[cfg(unix)]
#[gpui::test]
fn a_new_one_gets_the_question_with_its_lines(cx: &mut TestAppContext) {
    let rig = Rig::new(cx);
    std::fs::write(rig.home.join("pastes"), "").unwrap();
    let tabs = |cx: &mut TestAppContext| rig.reads(cx, |it| it.tabs().iter().count());
    let before = tabs(cx);
    let new = named(&whom(&rig, &rig.shop.clone(), cx), "Ask a New Claude Code").unwrap();
    assert_eq!(ask(&rig, &new, cx), None);
    until(cx, "it has it", |_| rig.has("claude.said"));
    assert_eq!(rig.says("claude.said"), format!("\u{1b}[200~{WHY}\u{1b}[201~\n"));
    assert_eq!(tabs(cx), before + 1);
    assert_same(rig.says("claude.where").trim(), &rig.shop);
}
