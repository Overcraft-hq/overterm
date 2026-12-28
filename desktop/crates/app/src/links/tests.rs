use gpui::{TestAppContext, Window};
use overterm_agents::attention::{Mark, Source};

use super::*;
use crate::editing::Editing;
use crate::host::{First, workspace};

struct Rig {
    editing: Editing,
    window: WindowHandle<Workspace>,
}

impl Rig {
    /// A window with tabs of these names, the last in front.
    fn new(names: &[&str], cx: &mut TestAppContext) -> Self {
        cx.executor().allow_parking();
        cx.update(overterm_editor::init);
        let mut editing = cx.update(|cx| Editing::isolated_with(None, cx));
        editing.launch.shell = Some("/bin/sh".into());
        let first = First::Terminal(None);
        let window = cx.add_window(|window, cx| workspace(&editing, first, window, cx));
        window.update(cx, |_, window, _| window.activate_window()).unwrap();
        let it = Self { editing, window };
        for at in 1..names.len() {
            it.window.update(cx, |it, window, cx| it.new_tab(window, cx)).unwrap();
            assert_eq!(it.tabs(cx).len(), at + 1);
        }
        for (tab, name) in it.tabs(cx).into_iter().zip(names) {
            it.does(cx, |it, window, cx| it.name_tab(tab, name, window, cx));
        }
        cx.run_until_parked();
        it
    }

    fn does<R>(
        &self,
        cx: &mut TestAppContext,
        what: impl FnOnce(&mut Workspace, &mut Window, &mut gpui::Context<Workspace>) -> R,
    ) -> R {
        self.window.update(cx, what).unwrap()
    }

    fn tabs(&self, cx: &mut TestAppContext) -> Vec<TabId> {
        self.does(cx, |it, _, _| it.tabs().iter().map(|it| it.id).collect())
    }

    fn front(&self, cx: &mut TestAppContext) -> TabId {
        self.does(cx, |it, _, _| it.tabs().selected_id().unwrap())
    }

    fn opens(&self, link: &str, cx: &mut TestAppContext) {
        cx.update(|cx| open(link, cx));
        cx.run_until_parked();
    }

    /// What the corner says of a link, and nothing else came of it.
    fn refused(&self, link: &str, cx: &mut TestAppContext) -> String {
        let before = (self.tabs(cx), self.front(cx));
        self.opens(link, cx);
        assert_eq!((self.tabs(cx), self.front(cx)), before, "{link}");
        self.does(cx, |it, _, _| it.corner_words()).map(|it| it.to_string()).unwrap_or_default()
    }

    fn question(&self, cx: &mut TestAppContext) -> Option<Question> {
        self.does(cx, |it, _, _| it.question().cloned())
    }
}

/// A look at the disk is on a thread of its own.
fn until(cx: &mut TestAppContext, what: &str, mut is_so: impl FnMut(&mut TestAppContext) -> bool) {
    let begun = std::time::Instant::now();
    while !is_so(cx) {
        assert!(begun.elapsed().as_secs() < 40, "never: {what}");
        std::thread::sleep(std::time::Duration::from_millis(5));
        cx.run_until_parked();
    }
}

#[gpui::test]
fn it_goes_to_a_tab(cx: &mut TestAppContext) {
    let rig = Rig::new(&["api", "docs", "Docs", "web"], cx);
    let tabs = rig.tabs(cx);
    assert_eq!(rig.front(cx), tabs[3]);
    rig.opens("overterm://tab?name=API", cx);
    assert_eq!(rig.front(cx), tabs[0]);
    // By its own link also where another has the name.
    rig.opens(&to_tab(tabs[2], "Docs"), cx);
    assert_eq!(rig.front(cx), tabs[2]);
    // One of another run names no tab of this one, but for its name.
    let number = tabs[1].number();
    rig.opens(&format!("overterm://tab?id={}&name=web", id(1, number)), cx);
    assert_eq!(rig.front(cx), tabs[3]);
    let why = rig.refused(&format!("overterm://tab?id={}", id(1, number)), cx);
    assert!(why.contains("The tab it names isn’t open."), "{why}");
    let why = rig.refused("overterm://tab?name=docs", cx);
    assert!(why.contains("2 open tabs have the name it gives."), "{why}");
}

#[gpui::test]
fn it_goes_to_the_tab_that_needs_you(cx: &mut TestAppContext) {
    let rig = Rig::new(&["one", "two"], cx);
    let why = rig.refused("overterm://attention", cx);
    assert!(why.contains("No tab waits for you."), "{why}");
    let first = rig.tabs(cx)[0];
    rig.does(cx, |it, window, cx| {
        let pane = it.tabs().get(first).unwrap().focused;
        it.tell(pane, Source::Screen, Mark::Waiting, "Which one?", window, cx);
    });
    rig.opens("overterm://attention", cx);
    assert_eq!(rig.front(cx), first);
}

#[gpui::test]
fn a_folder_is_asked_about_first(cx: &mut TestAppContext) {
    let rig = Rig::new(&["one"], cx);
    let folder = tempfile::tempdir().unwrap();
    let real = folder.path().canonicalize().unwrap();
    std::fs::create_dir(real.join("shop")).unwrap();
    std::fs::write(real.join("a file"), "").unwrap();
    std::os::unix::fs::symlink(real.join("shop"), real.join("harmless")).unwrap();
    let link = format!("overterm://open?path={}/harmless", real.display());
    for (answer, tabs) in [(None, 1), (Some(1), 1), (Some(0), 2)] {
        rig.opens(&link, cx);
        until(cx, "it asks", |cx| rig.question(cx).is_some());
        let question = rig.question(cx).unwrap();
        // Where it leads, and not what it is called.
        let shop = real.join("shop");
        assert!(question.words.starts_with(&format!("{}\n", shop.display())), "{question:?}");
        assert_eq!(rig.tabs(cx).len(), 1);
        rig.does(cx, |it, window, cx| it.answer(answer, window, cx));
        cx.run_until_parked();
        assert_eq!(rig.tabs(cx).len(), tabs, "{answer:?}");
    }
    let is_there = |it: &mut Workspace, _: &mut Window, _: &mut gpui::Context<Workspace>| {
        it.directory().map(std::path::Path::to_owned)
    };
    assert_eq!(rig.does(cx, is_there), Some(real.join("shop")));
    for missing in ["none", "a%20file"] {
        rig.opens(&format!("overterm://open?path={}/{missing}", real.display()), cx);
        until(cx, "it says why not", |cx| {
            let words = rig.does(cx, |it, _, _| it.corner_words());
            words.is_some_and(|it| it.contains("isn’t on this computer"))
        });
        assert_eq!(rig.question(cx), None);
    }
}

/// One link can't lay its question over another, nor go anywhere behind one.
#[gpui::test]
fn it_waits_behind_no_question(cx: &mut TestAppContext) {
    let rig = Rig::new(&["one", "two"], cx);
    let question =
        Question { title: "Sure?".into(), words: "Very?".into(), answers: vec!["Yes".into()] };
    rig.does(cx, |it, window, cx| it.ask_corner(question.clone(), |_, _, _, _| (), window, cx));
    for link in ["overterm://tab?name=one", "overterm://open?path=/", "overterm://open?path=/usr"] {
        let why = rig.refused(link, cx);
        assert!(!why.is_empty(), "{link}");
        assert_eq!(rig.question(cx).as_ref(), Some(&question));
    }
    let why = rig.refused("overterm://new-task", cx);
    assert!(why.contains("Answer the question on screen first"), "{why}");
}

#[gpui::test]
fn what_is_none_is_said_without_its_words(cx: &mut TestAppContext) {
    let rig = Rig::new(&["one"], cx);
    for (link, says) in [
        ("overterm://run?command=evil", "Overterm has no link of that kind."),
        ("overterm://tab?name=evil&run=evil", "It isn't written as an Overterm link is."),
        ("overterm://settings/evil", "This version has no settings page yet."),
        ("overterm://review?repo=evil/evil&number=1", "This version has no reviews yet."),
    ] {
        let why = rig.refused(link, cx);
        assert!(why.contains(says) && !why.contains("evil"), "{link}: {why}");
    }
}

/// The person's own Overterm has them.
#[gpui::test]
fn none_comes_to_a_run_like_this(cx: &mut TestAppContext) {
    let rig = Rig::new(&["one"], cx);
    assert!(!come_here(&rig.editing.launch.platform));
    // So nothing offers a link that would go to that one.
    let tab = rig.front(cx);
    let link = rig.window.read_with(cx, |it, _| it.link_to_front()).unwrap();
    assert_eq!((link, rig.tabs(cx)), (None, vec![tab]));
}

/// What it does there is New Task's own: nothing before the person presses Start.
#[gpui::test]
fn it_opens_new_tasks_sheet(cx: &mut TestAppContext) {
    let shop = tempfile::tempdir().unwrap();
    for arguments in [
        &["init", "-q", "-b", "main"][..],
        &[
            "-c",
            "user.name=a",
            "-c",
            "user.email=a@example.test",
            "commit",
            "-qm",
            "a",
            "--allow-empty",
        ],
    ] {
        let mut git = std::process::Command::new("git");
        git.args(arguments).current_dir(shop.path());
        git.env("GIT_CONFIG_GLOBAL", shop.path().join("none")).env("GIT_CONFIG_NOSYSTEM", "1");
        assert!(git.status().unwrap().success());
    }
    let rig = Rig::new(&["one"], cx);
    let folder = shop.path().canonicalize().unwrap();
    rig.does(cx, |it, window, cx| {
        it.open_terminal(Some(folder), Opening::Folder, None, window, cx);
    });
    rig.opens("overterm://new-task", cx);
    until(cx, "its sheet", |cx| rig.does(cx, |it, _, _| it.has_sheet()));
    assert_eq!(rig.tabs(cx).len(), 2);
}
