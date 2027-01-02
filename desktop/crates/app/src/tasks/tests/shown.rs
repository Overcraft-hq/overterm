//! What the board asks for, in a repository of the test's own: nothing goes that wasn't
//! said before, and what is put away comes back.

use overterm_tasks_view::{Does, Source};

use super::*;

impl Rig {
    fn does(&self, what: Does, cx: &mut TestAppContext) {
        let shown = Shown(self.editing.clone());
        self.window.update(cx, |it, window, cx| shown.does(what, it, window, cx)).unwrap();
    }

    /// A worktree beside the repository, as somebody makes one in a terminal.
    pub(super) fn beside(&self, name: &str) -> PathBuf {
        let worktree = self.home.join(format!("shop-{name}"));
        let branch = format!("feat/{name}");
        git(&self.shop, &["worktree", "add", "-q", "-b", &branch, worktree.to_str().unwrap()]);
        worktree
    }

    pub(super) fn begun(&self, name: &str) -> PathBuf {
        let worktree = self.beside(name);
        let mut task = Task::new(&worktree, &self.shop, format!("feat/{name}"), Timestamp::now());
        (task.text, task.agent) = ("Fix the cart".into(), Some(Agent::Claude));
        self.editing.launch.platform.folders().make(Folder::Support).unwrap();
        self.editing.began.files(|it| it.tasks.begin(task)).unwrap();
        worktree
    }

    fn has_branch(&self, name: &str) -> bool {
        let named = format!("refs/heads/feat/{name}");
        let mut git = Command::new("git");
        git.args(["rev-parse", "--verify", "--quiet", &named]).current_dir(&self.shop);
        git.output().unwrap().status.success()
    }
}

/// The title and the words of the question that comes.
#[track_caller]
fn asked(cx: &mut TestAppContext) -> (String, String) {
    until(cx, "a question", |cx| cx.has_pending_prompt());
    cx.pending_prompt().unwrap()
}

#[gpui::test]
fn a_worktree_goes_only_with_what_was_said(cx: &mut TestAppContext) {
    let rig = Rig::new(cx);
    let worktree = rig.begun("cart");
    std::fs::write(worktree.join("notes.txt"), "one").unwrap();
    rig.does(Does::Remove(worktree.clone()), cx);
    let (title, detail) = asked(cx);
    assert_eq!(title, "Force-remove “feat/cart”?");
    assert!(detail.contains("notes.txt"), "{detail}");
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    assert!(worktree.join("notes.txt").exists());

    rig.does(Does::Remove(worktree.clone()), cx);
    asked(cx);
    // Written while the question stood: nobody was asked about it.
    std::fs::write(worktree.join("more.txt"), "two").unwrap();
    cx.simulate_prompt_answer("Force Remove");
    let (_, detail) = asked(cx);
    assert!(detail.contains("more.txt"), "{detail}");
    assert!(worktree.join("notes.txt").exists());
    cx.simulate_prompt_answer("Force Remove");
    until(cx, "it is gone", |_| !worktree.exists() && rig.editing.began.all().is_empty());
    assert!(rig.has_branch("cart"), "its branch stays");
}

/// Its shell would be left in a folder that is gone. One opened while the question stood
/// counts too.
#[gpui::test]
fn one_with_a_tab_in_it_stays(cx: &mut TestAppContext) {
    let rig = Rig::new(cx);
    let worktree = rig.begun("cart");
    let opens = |cx: &mut TestAppContext| {
        let folder = Some(worktree.clone());
        rig.window
            .update(cx, |it, window, cx| it.open_terminal(folder, Opening::Here, None, window, cx))
            .unwrap()
    };
    let says_so = |cx: &mut TestAppContext| {
        until(cx, "it says so", |cx| rig.reads(cx, |it| it.corner_words().is_some()));
        let words = rig.reads(cx, |it| it.corner_words().unwrap());
        assert!(words.starts_with("A tab is open in it."), "{words}");
        assert!(worktree.exists());
    };
    rig.does(Does::Remove(worktree.clone()), cx);
    asked(cx);
    opens(cx);
    cx.simulate_prompt_answer("Remove");
    says_so(cx);
    rig.does(Does::Archive(worktree.clone()), cx);
    says_so(cx);
    assert!(!cx.has_pending_prompt());
}

#[gpui::test]
fn what_is_put_away_comes_back(cx: &mut TestAppContext) {
    let rig = Rig::new(cx);
    git(&rig.shop, &["config", "user.name", "Somebody"]);
    git(&rig.shop, &["config", "user.email", "somebody@example.test"]);
    let worktree = rig.begun("cart");
    std::fs::write(worktree.join("notes.txt"), "one").unwrap();
    rig.does(Does::Archive(worktree.clone()), cx);
    let (_, detail) = asked(cx);
    assert!(detail.contains("Commit its 1 file to feat/cart first"), "{detail}");
    cx.simulate_prompt_answer("Commit and Archive");
    until(cx, "it is put away", |_| {
        !worktree.exists() && rig.editing.began.all().iter().any(Task::is_archived)
    });
    assert!(rig.has_branch("cart"));

    let task = rig.editing.began.all().remove(0);
    rig.does(Does::Restore(Box::new(task)), cx);
    let question = rig.question(cx);
    assert!(question.title.starts_with("Resume "), "{question:?}");
    assert_eq!(std::fs::read_to_string(worktree.join("notes.txt")).unwrap(), "one");
    assert!(!rig.editing.began.all()[0].is_archived());
    rig.answers(1, cx);
    assert!(!rig.has("claude.where"), "only its shell was wanted");
}

/// Two agents side by side: each has a worktree of its own, and is told the whole task.
#[gpui::test]
fn several_agents_get_the_same_task(cx: &mut TestAppContext) {
    let rig = Rig::new(cx);
    let other = |text: &str| text.replace("claude", "codex");
    let codex = rig.home.join("bin").join("codex");
    std::fs::write(&codex, other(AGENT)).unwrap();
    #[cfg(unix)]
    {
        let may_run = std::os::unix::fs::PermissionsExt::from_mode(0o755);
        std::fs::set_permissions(&codex, may_run).unwrap();
    }
    std::fs::write(rig.home.join("profile.ps1"), format!("{PROFILE}{}", other(PROFILE))).unwrap();
    rig.inside(cx).dispatch_action(NewTaskCommand);
    until(cx, "the sheet", |cx| rig.reads(cx, Workspace::has_sheet));
    let mut inside = rig.inside(cx);
    inside.simulate_input("feat/cart");
    let mut press = |name: &'static str| {
        inside.update(|window, _| window.refresh());
        inside.run_until_parked();
        let at = inside.debug_bounds(name).unwrap_or_else(|| panic!("no {name}")).center();
        inside.simulate_click(at, Modifiers::none());
        inside.run_until_parked();
    };
    press("try several");
    for (agent, name) in [(Agent::Claude, "try Claude"), (Agent::Codex, "try Codex")] {
        assert_eq!(format!("try {}", agent.name()), name);
    }
    // The one that would have started is among them by itself, if there is one.
    let is_offered = rig.editing.settings.read_with(cx, |it, _| {
        it.value("agents.newTaskAgent").as_ref().and_then(Value::as_str) == Some("claude")
    });
    if !is_offered {
        press("try Claude");
    }
    press("try Codex");
    press("text");
    inside.simulate_input("Fix the cart");
    inside.simulate_keystrokes("enter");
    let begun = Instant::now();
    until(cx, "both were told", |cx| {
        let is_so = rig.has("claude.said") && rig.has("codex.said");
        // Which of them, and what it is at: a log tells of nothing else.
        if !is_so && begun.elapsed() > Duration::from_secs(35) {
            let panes =
                rig.reads(cx, |it| it.terminals().map(|it| it.1.clone()).collect::<Vec<_>>());
            let shows = |it: &TerminalPane, _: &App| it.text().trim().to_owned();
            let shows: Vec<String> = panes.iter().map(|it| it.read_with(cx, shows)).collect();
            let has = ["claude.where", "claude.said", "codex.where", "codex.said"];
            panic!("{:?}; {shows:#?}", has.map(|it| (it, rig.has(it))));
        }
        is_so
    });
    for (name, folder) in
        [("claude", "shop-wt-feat-cart-claude"), ("codex", "shop-wt-feat-cart-codex")]
    {
        assert_eq!(rig.says(&format!("{name}.said")).trim(), "Fix the cart");
        assert!(rig.says(&format!("{name}.where")).trim().ends_with(folder));
    }
    let all = rig.editing.began.all();
    assert_eq!(all.len(), 2);
    assert!(all[0].comparison.is_some() && all[0].comparison == all[1].comparison);
    rig.reads(cx, |it| {
        assert_eq!(it.tabs().groups().len(), 1);
        assert_eq!(it.tabs().groups()[0].name, "feat/cart");
        assert_eq!(it.shown_aside().map(|it| it.about().id), Some("comparison"));
    });
}
