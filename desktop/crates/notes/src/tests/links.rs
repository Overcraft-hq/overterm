//! Where a link of an open note's text goes, with no panel on screen.

use gpui::TestAppContext;
use overterm_notes::live::To;

use super::stage::{stage, unchosen, wishes};
use crate::Goes;

fn note(target: &str, anchor: Option<&str>, is_markdown: bool) -> To {
    To::Note { target: target.into(), anchor: anchor.map(Into::into), is_markdown }
}

#[gpui::test]
fn a_link_is_followed_with_the_panel_away(cx: &mut TestAppContext) {
    let files = [
        ("Idea.md", "[[Plan#Goals]]"),
        ("In/Plan.md", "# Goals\n"),
        ("All.base", "views: []\n"),
        ("tool.sh", "exit\n"),
    ];
    let mut stage = unchosen(cx, &files);
    let (hub, wishes) = (stage.hub.clone(), wishes(stage.top()));
    hub.update(&mut stage.cx, |it, cx| it.set(wishes, cx));
    let book = hub.read_with(&stage.cx, |it, _| it.vault()).unwrap();
    stage.window(|it, window, cx| it.toggle_sidebar(window, cx));
    assert!(book.read_with(&stage.cx, |it, _| it.shown.is_empty()));

    let idea = stage.top().join("Idea.md");
    let mut goes = Vec::new();
    let links = [
        note("Plan", Some("Goals"), false),
        note("In/Plan.md", None, true),
        note("", Some("^b"), false),
        note("Idea", Some("Goals"), false),
        note("All.base", None, false),
        note("tool.sh", None, true),
        note("no.png", None, false),
        note("New", None, false),
        To::Address("https://x.dev".into()),
        To::Address("ssh://x.dev".into()),
    ];
    for to in &links {
        let mut going = hub.update(&mut stage.cx, |it, cx| it.follow(&idea, to, cx));
        stage.until("it goes", |_| {
            use futures::FutureExt as _;
            match (&mut going).now_or_never() {
                Some(it) => goes.push(it),
                None => return false,
            }
            true
        });
        stage.cx.run_until_parked();
        // Read for that, and no longer.
        assert!(book.read_with(&stage.cx, |it, _| it.shown.is_empty()));
    }
    let nowhere = |it: &Goes| matches!(it, Goes::Nowhere(_));
    assert!(nowhere(&goes[6]) && nowhere(&goes[9]), "{goes:?}");
    goes.remove(9);
    goes.remove(6);
    // By the vault's own form of a path, on every system.
    let vault = book.read_with(&stage.cx, |it, _| it.vault.clone()).unwrap();
    let place = |path: &str| vault.place(path).unwrap();
    let plan = place("In/Plan.md");
    let wanted = [
        Goes::Note { file: plan.clone(), anchor: Some("Goals".into()) },
        Goes::Note { file: plan, anchor: None },
        Goes::Here(Some("^b".into())),
        Goes::Here(Some("Goals".into())),
        Goes::Open(place("All.base")),
        Goes::Reveal(place("tool.sh")),
        Goes::Note { file: place("New.md"), anchor: None },
        Goes::Out("https://x.dev".into()),
    ];
    assert_eq!(goes, wanted);
    // Nobody had written it.
    assert!(stage.top().join("New.md").exists());

    // A note of no vault that is open.
    hub.update(&mut stage.cx, |it, cx| it.set(crate::Wishes::default(), cx));
    let going = hub.update(&mut stage.cx, |it, cx| it.follow(&idea, &links[0], cx));
    let went = stage.cx.foreground_executor().clone().block_on(going);
    assert!(nowhere(&went));
}

/// Only a note's text has one: not a base's, nor another file's.
#[gpui::test]
fn the_note_in_front_is_turned(cx: &mut TestAppContext) {
    let mut stage = stage(cx, &[("Plan.md", "one\n"), ("All.base", "views: []\n")]);
    stage.opens("All.base");
    stage.runs("notes.livePreview");
    assert!(stage.failed().unwrap().starts_with("Open a note first"));
    assert_eq!(stage.handed.turned.get(), 0);
    stage.opens("Plan.md");
    stage.runs("notes.livePreview");
    assert_eq!(stage.handed.turned.get(), 1);
}
