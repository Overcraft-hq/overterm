//! Where a link of an open note's text goes, with no panel on screen.

use gpui::TestAppContext;
use overterm_notes::live::To;
use overterm_notes::mention::Mention;

use super::stage::{Stage, put, stage, unchosen, wishes};
use crate::{Goes, Notes};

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

/// Where a place in the code goes that a note names.
fn code(stage: &mut Stage, note: &str, word: &str) -> Goes {
    let (file, to) = (stage.top().join(note), To::Code(Mention::parse(word).unwrap()));
    let hub = stage.hub.clone();
    let mut going = hub.update(&mut stage.cx, |it, cx| it.follow(&file, &to, cx));
    let mut went = None;
    stage.until("it goes", |_| {
        use futures::FutureExt as _;
        went = (&mut going).now_or_never();
        went.is_some()
    });
    went.unwrap()
}

/// Of the checkout that the note's property says, where that is open, and of those that
/// are; never of another folder of the disk.
#[gpui::test]
fn a_place_in_the_code_is_found_in_an_open_checkout(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let [one, two, shut] = ["one", "two", "shut"].map(|it| folder.path().join(it));
    for (checkout, file) in
        [(&one, "src/a.rs"), (&two, "src/a.rs"), (&two, "b.rs"), (&shut, "c.rs")]
    {
        put(checkout, file, "1\n2\n3\n");
    }
    let own = format!("---\ncheckout: {}\n---\n", two.display());
    let of_shut = format!("---\ncheckout: {}\n---\n", shut.display());
    let files = [("Idea.md", "it"), ("Own.md", &own), ("Shut.md", &of_shut)];
    // With the panel away nobody has read the vault: a note's property is looked for.
    let mut stage = unchosen(cx, &files);
    let (hub, wishes) = (stage.hub.clone(), wishes(stage.top()));
    hub.update(&mut stage.cx, |it, cx| it.set(wishes, cx));
    stage.window(|it, window, cx| it.toggle_sidebar(window, cx));
    let nowhere = Goes::Nowhere(
        "“src/a.rs:2” names a file of a checkout, and no tab is in one: open a tab in it first."
            .into(),
    );
    assert_eq!(code(&mut stage, "Idea.md", "src/a.rs:2"), nowhere);
    *stage.handed.checkouts.borrow_mut() = vec![one.clone(), two.clone()];
    let at = |checkout: &std::path::Path, file: &str, line| Goes::Code {
        file: checkout.join(file),
        line,
        column: None,
    };
    assert_eq!(code(&mut stage, "Idea.md", "src/a.rs:2"), at(&one, "src/a.rs", Some(2)));
    assert_eq!(
        code(&mut stage, "Idea.md", "./b.rs:3"),
        at(&two, "b.rs", Some(3)),
        "the first that has it"
    );
    assert_eq!(code(&mut stage, "Own.md", "src/a.rs"), at(&two, "src/a.rs", None));
    assert!(matches!(code(&mut stage, "Shut.md", "c.rs:1"), Goes::Nowhere(_)), "it isn't open");
}

/// What the pointer is told over a link of a note's text.
#[gpui::test]
fn a_glance_at_where_a_link_goes(cx: &mut TestAppContext) {
    let checkout = tempfile::tempdir().unwrap();
    put(checkout.path(), "src/a.rs", "one\ntwo\nthree\n");
    let files = [
        ("Idea.md", "it"),
        ("Plan.md", "# Plan\nfirst\n# Goals\nit\n"),
        ("All.base", "views: []\n"),
    ];
    let mut stage = stage(cx, &files);
    *stage.handed.checkouts.borrow_mut() = vec![checkout.path().to_owned()];
    let help = Notes::help(&stage.hub, &stage.top().join("Idea.md"));
    let mut glance = |to: To| {
        let text = "# Here\nas it is typed".into();
        let mut coming = stage.cx.update(|_, cx| help.glance(&to, &text, cx))?;
        let mut came = None;
        stage.until("it is said", |_| {
            use futures::FutureExt as _;
            came = (&mut coming).now_or_never();
            came.is_some()
        });
        came.unwrap()
    };
    assert_eq!(glance(note("Plan", Some("Goals"), false)).unwrap(), "Plan › Goals\n\n# Goals\nit");
    let here = glance(note("", None, false)).unwrap();
    assert_eq!(here, "Idea\n\n# Here\nas it is typed");
    assert!(glance(note("New", None, false)).unwrap().starts_with("“New” isn’t written yet"));
    assert_eq!(glance(note("All.base", None, false)), None);
    assert_eq!(glance(To::Address("https://x.dev".into())), None);
    let code = glance(To::Code(Mention::parse("src/a.rs:2").unwrap())).unwrap();
    assert!(code.starts_with("src/a.rs:2 — ") && code.contains("2  two"), "{code}");
}
