use gpui::{TestAppContext, Window};
use overterm_agents::attention::{Mark, Source as Told};

use super::*;
use crate::host::{First, workspace};

/// It starts at once on every system.
const SHELL: &str = if cfg!(windows) { "cmd" } else { "/bin/sh" };

/// A folder as a link has it: Windows' own beginning of a whole path isn't in one.
fn quoted(folder: &Path) -> String {
    let folder = folder.to_str().unwrap();
    let folder = folder.strip_prefix(r"\\?\").unwrap_or(folder);
    let is_plain = |it: u8| it.is_ascii_alphanumeric() || b"/.-_:".contains(&it);
    let byte = |it: u8| if is_plain(it) { char::from(it).into() } else { format!("%{it:02X}") };
    folder.bytes().map(byte).collect()
}

fn git(folder: &Path, arguments: &[&str]) {
    let mut git = std::process::Command::new("git");
    git.args(["-c", "user.name=a", "-c", "user.email=a@example.test"]).args(arguments);
    git.current_dir(folder);
    git.env("GIT_CONFIG_GLOBAL", folder.join("none")).env("GIT_CONFIG_NOSYSTEM", "1");
    assert!(git.status().unwrap().success());
}

struct Rig {
    editing: Editing,
    window: WindowHandle<Workspace>,
}

/// A test that fails half way leaves none of its shells: nobody else ends them.
impl Drop for Rig {
    fn drop(&mut self) {
        self.editing.launch.processes.shutdown(Duration::from_millis(200));
    }
}

impl Rig {
    /// A window with tabs of these names, the last in front.
    fn new(names: &[&str], cx: &mut TestAppContext) -> Self {
        cx.executor().allow_parking();
        cx.update(overterm_editor::init);
        let mut editing = cx.update(|cx| Editing::isolated_with(None, cx));
        editing.launch.shell = Some(SHELL.into());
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
        cx.update(|cx| open(link, &self.editing, cx));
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
        it.tell(pane, Told::Screen, Mark::Waiting, "Which one?", window, cx);
    });
    rig.opens("overterm://attention", cx);
    assert_eq!(rig.front(cx), first);
}

#[gpui::test]
fn a_folder_is_asked_about_first(cx: &mut TestAppContext) {
    let rig = Rig::new(&["one"], cx);
    let folder = tempfile::tempdir().unwrap();
    let real = folder.path().canonicalize().unwrap();
    let shop = real.join("my shop");
    std::fs::create_dir(&shop).unwrap();
    std::fs::write(real.join("a file"), "").unwrap();
    // Windows lets few make one.
    #[cfg(unix)]
    std::os::unix::fs::symlink(&shop, real.join("harmless")).unwrap();
    let named = if cfg!(unix) { real.join("harmless") } else { shop.clone() };
    let link = format!("overterm-preview://open?path={}", quoted(&named));
    for (answer, tabs) in [(None, 1), (Some(1), 1), (Some(0), 2)] {
        rig.opens(&link, cx);
        until(cx, "it asks", |cx| rig.question(cx).is_some());
        let question = rig.question(cx).unwrap();
        // Where it leads, and not what it is called.
        let shown = shop.to_str().unwrap();
        let shown = shown.strip_prefix(r"\\?\").unwrap_or(shown);
        assert!(question.words.starts_with(&format!("{shown}\n")), "{question:?}");
        assert_eq!(rig.tabs(cx).len(), 1);
        rig.does(cx, |it, window, cx| it.answer(answer, window, cx));
        cx.run_until_parked();
        assert_eq!(rig.tabs(cx).len(), tabs, "{answer:?}");
    }
    let is_there = |it: &mut Workspace, _: &mut Window, _: &mut gpui::Context<Workspace>| {
        it.directory().map(std::path::Path::to_owned)
    };
    let there = rig.does(cx, is_there).unwrap();
    assert_eq!(there.canonicalize().unwrap(), shop);
    for missing in ["none", "a file"] {
        rig.opens(&format!("overterm://open?path={}", quoted(&real.join(missing))), cx);
        until(cx, "it says why not", |cx| {
            let words = rig.does(cx, |it, _, _| it.corner_words());
            words.is_some_and(|it| it.contains("isn’t on this computer"))
        });
        assert_eq!(rig.question(cx), None);
    }
}

/// Looking at the disk takes a moment, in which another can come.
#[gpui::test]
fn of_two_at_once_one_asks_and_the_other_is_refused(cx: &mut TestAppContext) {
    let rig = Rig::new(&["one"], cx);
    let folder = tempfile::tempdir().unwrap();
    let link = format!("overterm://open?path={}", quoted(&folder.path().canonicalize().unwrap()));
    cx.update(|cx| {
        open(&link, &rig.editing, cx);
        open(&link, &rig.editing, cx);
    });
    until(cx, "it says why not", |cx| {
        rig.does(cx, |it, _, _| it.corner_words()).is_some_and(|it| it.contains("Answer"))
    });
    assert!(rig.question(cx).is_some());
    rig.does(cx, |it, window, cx| it.answer(None, window, cx));
    cx.run_until_parked();
    assert_eq!((rig.question(cx), rig.tabs(cx).len()), (None, 1));
}

/// It is asked in one window alone: a link that is in two is done twice.
#[gpui::test]
fn one_window_asks(cx: &mut TestAppContext) {
    let rig = Rig::new(&["one"], cx);
    let first = First::Terminal(None);
    let other = cx.add_window(|window, cx| workspace(&rig.editing, first, window, cx));
    cx.run_until_parked();
    let folder = tempfile::tempdir().unwrap();
    rig.opens(
        &format!("overterm://open?path={}", quoted(&folder.path().canonicalize().unwrap())),
        cx,
    );
    let asked = |cx: &mut TestAppContext| {
        let there = other.update(cx, |it, _, _| it.question().is_some()).unwrap();
        (rig.question(cx).is_some(), there)
    };
    until(cx, "one asks", |cx| asked(cx) != (false, false));
    assert_ne!(asked(cx), (true, true));
}

/// In a tab of the window in front, or not at all while something is asked there.
#[gpui::test]
fn a_file_of_another_start_opens_beside_what_is_there(cx: &mut TestAppContext) {
    let rig = Rig::new(&["one"], cx);
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("a.txt");
    std::fs::write(&file, "x").unwrap();
    let asked = crate::editing::Asked::File(file);
    let question =
        Question { title: "Sure?".into(), words: "Very?".into(), answers: vec!["Yes".into()] };
    rig.does(cx, |it, window, cx| it.ask_corner(question, |_, _, _, _| (), window, cx));
    let does = |cx: &mut TestAppContext| {
        cx.update(|cx| crate::handed::does(&asked, &rig.editing, cx));
        cx.run_until_parked();
    };
    does(cx);
    assert_eq!(rig.tabs(cx).len(), 1);
    let said = rig.does(cx, |it, _, _| it.corner_words());
    assert!(said.is_some_and(|it| it.contains("Answer the question")));
    rig.does(cx, |it, window, cx| it.answer(None, window, cx));
    does(cx);
    assert_eq!(rig.tabs(cx).len(), 2);
    does(cx);
    assert_eq!(rig.tabs(cx).len(), 2, "it is there");
}

#[test]
fn of_what_comes_at_once_one_is_done() {
    let of = |all: &[&str]| first(all.iter().map(|it| (*it).to_owned()).collect());
    let one = "overterm-preview://attention";
    assert_eq!(of(&["file:///a", one, "overterm://new-task"]).as_deref(), Some(one));
    assert_eq!(of(&["file:///a", "https://example.test"]), None);
    assert_eq!(of(&[]), None);
}

#[gpui::test]
fn it_opens_settings_where_it_says(cx: &mut TestAppContext) {
    let rig = Rig::new(&["one"], cx);
    let shown =
        |cx: &mut TestAppContext| rig.does(cx, |it, _, _| it.shown_page().map(|it| it.about().id));
    let settings = |cx: &mut TestAppContext| {
        let view = rig.does(cx, |it, _, _| it.view_of(SETTINGS.id)).unwrap();
        view.downcast::<SettingsPage>().ok().unwrap()
    };
    let why = rig.refused("overterm://settings/no.such", cx);
    assert!(why.contains("This version has no setting of that name."), "{why}");
    assert_eq!(shown(cx), None);
    rig.opens("overterm://settings/appearance.paneHeaders", cx);
    assert_eq!(shown(cx), Some(SETTINGS.id));
    let page = settings(cx);
    let title = spec("appearance.paneHeaders").unwrap().title;
    page.read_with(cx, |it, cx| assert_eq!(it.place(cx), (Section::Appearance, title)));
    // It stays where it is asked for again, and what was looked for goes.
    rig.opens("overterm://settings/shortcuts", cx);
    assert_eq!(shown(cx), Some(SETTINGS.id));
    page.read_with(cx, |it, cx| assert_eq!(it.place(cx), (Section::Shortcuts, "")));
    rig.opens("overterm://settings", cx);
    page.read_with(cx, |it, cx| assert_eq!(it.place(cx), (Section::Shortcuts, "")));
}

#[gpui::test]
fn a_review_is_asked_about_first(cx: &mut TestAppContext) {
    let shop = tempfile::tempdir().unwrap();
    let root = overterm_platform::real_path(shop.path()).unwrap();
    git(&root, &["init", "-q"]);
    git(&root, &["remote", "add", "fork", "https://github.com/me/shop.git"]);
    git(&root, &["remote", "add", "origin", "git@github.com:Acme/shop.git"]);
    std::fs::create_dir(root.join("src")).unwrap();
    let rig = Rig::new(&["one"], cx);
    let link = "overterm-preview://review?repo=acme/shop&number=12";
    let page = |cx: &mut TestAppContext| rig.does(cx, |it, _, _| it.shown_page().is_some());
    let says_no = |link: &str, cx: &mut TestAppContext| {
        let begins = |it: &mut Workspace, window: &mut Window, cx: &mut gpui::Context<_>| {
            say_of("Other", it, String::new(), window, cx);
        };
        rig.does(cx, begins);
        rig.opens(link, cx);
        until(cx, "it says why not", |cx| {
            let words = rig.does(cx, |it, _, _| it.corner_words());
            words.is_some_and(|it| it.contains("No open tab is in the repository it names."))
        });
        assert_eq!(rig.question(cx), None);
    };
    says_no(link, cx);
    rig.does(cx, |it, window, cx| {
        it.open_terminal(Some(root.join("src")), Opening::Folder, None, window, cx);
    });
    cx.run_until_parked();
    // A fork's 12 isn't its parent's.
    says_no("overterm://review?repo=me/shop&number=12", cx);
    for answer in [None, Some(1)] {
        rig.opens(link, cx);
        until(cx, "it asks", |cx| rig.question(cx).is_some());
        let question = rig.question(cx).unwrap();
        assert_eq!(question.title, "Open a review of pull request #12?");
        let shown = root.to_str().unwrap();
        for said in ["github.com/acme/shop\n", shown, "gh reads the pull request"] {
            assert!(question.words.contains(said), "{said}: {question:?}");
        }
        assert!(!page(cx));
        rig.does(cx, |it, window, cx| it.answer(answer, window, cx));
        cx.run_until_parked();
        assert!(!page(cx), "{answer:?}");
    }
    // Where the folder is gone gh can't start: a test asks no server.
    #[cfg(unix)]
    {
        rig.opens(link, cx);
        until(cx, "it asks", |cx| rig.question(cx).is_some());
        shop.close().unwrap();
        rig.does(cx, |it, window, cx| it.answer(Some(0), window, cx));
        cx.run_until_parked();
        let shown = rig.does(cx, |it, _, _| it.shown_page().map(|it| it.about().id));
        assert_eq!(shown, Some(overterm_review::REVIEW.id));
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
        ("overterm://settings/evil", "This version has no setting of that name."),
    ] {
        let why = rig.refused(link, cx);
        assert!(why.contains(says) && !why.contains("evil"), "{link}: {why}");
    }
}

/// The person's own app has them.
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
    git(shop.path(), &["init", "-q", "-b", "main"]);
    git(shop.path(), &["commit", "-qm", "a", "--allow-empty"]);
    let rig = Rig::new(&["one"], cx);
    let folder = shop.path().canonicalize().unwrap();
    rig.does(cx, |it, window, cx| {
        it.open_terminal(Some(folder), Opening::Folder, None, window, cx);
    });
    rig.opens("overterm://new-task", cx);
    until(cx, "its sheet", |cx| rig.does(cx, |it, _, _| it.has_sheet()));
    assert_eq!(rig.tabs(cx).len(), 2);
}
