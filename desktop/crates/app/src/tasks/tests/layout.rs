//! A task with a saved layout: its tabs beside the task's, in the new worktree.

use overterm_saved_layouts::{self as saved, Agent as SavedAgentName, Leaf, Pane, Tab};

use super::*;

/// Writes down where it ran, beside what the setup left there.
const TELLS: &str = if cfg!(windows) { "cmd /c \"dir /b ..> ran\"" } else { "ls .. > ran" };

/// A tab with a command in `api` beside Claude Code, and one alone in a folder that is gone.
pub(super) fn morning(command: &str) -> SavedLayout {
    let shell = Leaf::new("api", None, Some(command.into()), None, None, None);
    let agent = Leaf::new("", Some(SavedAgentName::Claude), None, None, None, None);
    let split = Pane::Split {
        axis: "horizontal".into(),
        ratio: 0.5,
        first: Box::new(Pane::Pane(shell)),
        second: Box::new(Pane::Pane(agent)),
    };
    let tab = |title: &str, panes| Tab {
        title: Some(title.into()),
        color: None,
        panes,
        focused_pane: None,
    };
    let gone = Pane::Pane(Leaf::new("gone", None, None, None, None, None));
    SavedLayout {
        name: "Morning".into(),
        color: Some("green".into()),
        tabs: vec![tab("work", split), tab("notes", gone)],
    }
}

impl Rig {
    pub(super) fn keeps(&self, layout: &SavedLayout) {
        std::fs::create_dir_all(self.shop.join("api")).unwrap();
        std::fs::write(self.shop.join("api/cart.txt"), "").unwrap();
        git(&self.shop, &["add", "."]);
        git(&self.shop, &["commit", "-q", "-m", "api"]);
        self.editing.launch.platform.folders().make(Folder::Support).unwrap();
        saved::save(layout, &layouts::file(&self.editing)).unwrap();
    }

    /// The sheet with the layout chosen, not sent off yet.
    fn sheet_with_it(&self, branch: &str, setup: &str, cx: &mut TestAppContext) {
        self.inside(cx).dispatch_action(NewTaskCommand);
        until(cx, "the sheet", |cx| self.reads(cx, Workspace::has_sheet));
        let mut inside = self.inside(cx);
        inside.simulate_resize(gpui::size(gpui::px(900.0), gpui::px(1400.0)));
        inside.simulate_input(branch);
        for (button, words) in [("command", setup), ("layout 1", "")] {
            let at = inside.debug_bounds(button).unwrap_or_else(|| panic!("no {button}")).center();
            inside.simulate_click(at, Modifiers::none());
            inside.simulate_input(words);
        }
    }

    fn creates_it(&self, cx: &mut TestAppContext) {
        let mut inside = self.inside(cx);
        let at = inside.debug_bounds("create").unwrap().center();
        inside.simulate_click(at, Modifiers::none());
    }

    fn titles(&self, cx: &mut TestAppContext) -> Vec<String> {
        self.reads(cx, |it| it.tabs().iter().map(|it| it.title().to_owned()).collect())
    }
}

/// First the setup, then the tabs; the task's stays in front, and the commands run there.
#[gpui::test]
fn a_layout_opens_beside_the_task(cx: &mut TestAppContext) {
    let rig = Rig::new(cx);
    rig.keeps(&morning(TELLS));
    rig.sheet_with_it("feat/cart", LINES.works, cx);
    rig.creates_it(cx);
    until(cx, "its tabs", |cx| rig.titles(cx).len() == 4);
    let worktree = rig.home.join("shop-wt-feat-cart");
    assert!(worktree.join("ready").is_file(), "the setup was over first");
    let (titles, name, color, members, front) = rig.reads(cx, |it| {
        let tabs = it.tabs();
        let front = tabs.selected().unwrap();
        let group = tabs.group_of(front.id).expect("an island");
        let members = tabs.in_group(group.id).map(|it| it.title().to_owned());
        let titles: Vec<_> = tabs.iter().map(|it| it.title().to_owned()).collect();
        let front = front.title().to_owned();
        (titles, group.name.clone(), group.color.name(), members.collect::<Vec<_>>(), front)
    });
    assert_eq!(members, ["feat/cart", "work", "notes"]);
    assert_eq!(titles[1..], members);
    assert_eq!((name.as_str(), color.to_lowercase().as_str()), ("feat/cart", "green"));
    assert_eq!(front, "feat/cart");

    let panes = rig.reads(cx, |it| {
        let tabs: Vec<TabId> = it.tabs().iter().skip(2).map(|it| it.id).collect();
        layouts::panes_of(it, &tabs)
    });
    let panes: Vec<_> = panes.into_iter().map(|it| it.unwrap().upgrade().unwrap()).collect();
    let folders = rig.reads(cx, |it| {
        panes.iter().map(|pane| it.folder_of(pane).unwrap().to_owned()).collect::<Vec<_>>()
    });
    assert_same(&folders[0], worktree.join("api"));
    assert_same(&folders[1], &worktree);
    assert_same(&folders[2], &worktree);
    // Nobody looked at its tab.
    let ran = worktree.join("api/ran");
    until(cx, "its command ran", |_| {
        std::fs::read_to_string(&ran).is_ok_and(|it| it.contains("ready"))
    });
    // As every other is: with what it may not do.
    until(cx, "its agent is there", |cx| {
        let text = panes[1].read_with(cx, |it, _| it.text());
        text.contains("\nready") && text.replace('\n', "").contains("--disallowedTools")
    });
    until(cx, "the task's agent runs", |_| rig.has("claude.where"));
}

/// A setup that failed: nothing of the layout runs by itself either.
#[gpui::test]
fn a_layout_waits_for_a_setup_that_failed(cx: &mut TestAppContext) {
    let rig = Rig::new(cx);
    rig.keeps(&morning(TELLS));
    rig.sheet_with_it("fix/one", LINES.fails, cx);
    rig.creates_it(cx);
    let question = rig.question(cx);
    assert!(question.words.ends_with("The layout “Morning” waits too."), "{question:?}");
    assert_eq!(rig.titles(cx).len(), 2);
    rig.answers(1, cx);
    cx.executor().advance_clock(Duration::from_secs(5));
    cx.run_until_parked();
    assert_eq!(rig.titles(cx).len(), 2);

    // A shell alone is asked about too, for the layout's sake.
    rig.sheet_with_it("fix/two", "", cx);
    let mut inside = rig.inside(cx);
    let at = inside.debug_bounds("start Shell only").unwrap().center();
    inside.simulate_click(at, Modifiers::none());
    rig.creates_it(cx);
    let question = rig.question(cx);
    assert_eq!(question.title, "The layout “Morning” isn’t opened yet.");
    rig.answers(0, cx);
    until(cx, "its tabs", |cx| rig.titles(cx).len() == 5);
}

/// Deleted while the sheet was open: that is said, and the task begins.
#[gpui::test]
fn a_task_begins_without_a_layout_that_is_gone(cx: &mut TestAppContext) {
    let rig = Rig::new(cx);
    rig.keeps(&morning(TELLS));
    rig.sheet_with_it("feat/cart", "", cx);
    saved::remove("Morning", &layouts::file(&rig.editing)).unwrap();
    rig.creates_it(cx);
    until(cx, "it is said", |cx| {
        let words = rig.reads(cx, |it| it.corner_words());
        words.is_some_and(|it| it.contains("The layout “Morning” is no longer saved"))
    });
    until(cx, "the agent runs", |_| rig.has("claude.where"));
    assert_eq!(rig.titles(cx).len(), 2);
}

#[gpui::test]
fn a_worktree_that_failed_opens_no_layout(cx: &mut TestAppContext) {
    let rig = Rig::new(cx);
    rig.keeps(&morning(TELLS));
    std::fs::create_dir(rig.home.join("shop-wt-feat-cart")).unwrap();
    std::fs::write(rig.home.join("shop-wt-feat-cart/mine"), "").unwrap();
    rig.sheet_with_it("feat/cart", "", cx);
    rig.creates_it(cx);
    until(cx, "why", |cx| rig.inside(cx).debug_bounds("error").is_some());
    assert!(rig.reads(cx, Workspace::has_sheet));
    assert_eq!(rig.titles(cx).len(), 1);
}
