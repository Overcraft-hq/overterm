//! Repositories of the tests' own, in an isolated run's home: never a person's.
//! A push goes to a bare repository beside them, never a server.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

use gpui::{Entity, TestAppContext, VisualTestContext, WeakEntity, px, size};
use overterm_git::history::HistoryEdit;
use overterm_git::state::InProgress;
use overterm_platform::process::Processes;
use overterm_platform::process::warden::Guard;
use overterm_platform::watch::{Change, Item};
use overterm_platform::{App, Folder, Platform};
use overterm_window::{ChromeTheme, Tone};

use crate::panel::{OvergitPanel, counts};
use crate::read::{Reader, Work};
use crate::section::{Row, Section};

const APP: App = App { id: "overterm.test.overgit", name: "Test", folder: "test-overgit" };

/// A repository, `shop`, on `main`: two commits, a branch `fix` merged back
/// in, and a branch `idea` left where it is.
struct Home {
    platform: Platform,
    processes: Processes,
}

impl Home {
    fn new() -> Self {
        let platform = Platform::isolated(APP).unwrap();
        let processes = Processes::new(Guard::Nobody).unwrap();
        let it = Self { platform, processes };
        it.write("shop/README.md", "# Shop\n");
        it.git(&["init", "--quiet", "--initial-branch=main"]);
        it.git(&["config", "user.name", "Test"]);
        it.git(&["config", "user.email", "test@example.com"]);
        it.git(&["add", "--all"]);
        it.git(&["commit", "--quiet", "--message=one"]);
        it.git(&["checkout", "--quiet", "-b", "fix"]);
        it.write("shop/fix.txt", "fixed\n");
        it.git(&["add", "--all"]);
        it.git(&["commit", "--quiet", "--message=the fix"]);
        it.git(&["checkout", "--quiet", "main"]);
        it.write("shop/main.txt", "main\n");
        it.git(&["add", "--all"]);
        it.git(&["commit", "--quiet", "--message=two"]);
        it.git(&["merge", "--quiet", "--no-edit", "--no-ff", "fix"]);
        it.git(&["branch", "idea"]);
        it
    }

    fn path(&self, path: &str) -> PathBuf {
        self.platform.folders().path(Folder::Home).join(path)
    }

    fn shop(&self) -> PathBuf {
        self.path("shop")
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.path(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn git_in(&self, folder: &str, arguments: &[&str]) -> String {
        let home = self.platform.folders().path(Folder::Home);
        let folder = self.path(folder);
        std::fs::create_dir_all(&folder).unwrap();
        let ended = Command::new("git")
            .args(arguments)
            .current_dir(folder)
            .env("GIT_CONFIG_GLOBAL", home.join("no-config"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("HOME", home)
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&ended.stderr);
        assert!(ended.status.success(), "git {arguments:?}: {said}");
        String::from_utf8_lossy(&ended.stdout).into_owned()
    }

    fn git(&self, arguments: &[&str]) -> String {
        self.git_in("shop", arguments)
    }

    fn reader(&self) -> Reader {
        Reader::new(&self.processes, &self.platform.environment()).expect("git")
    }
}

struct Stage<'a> {
    panel: Entity<OvergitPanel>,
    home: Home,
    cx: &'a mut VisualTestContext,
}

fn open(cx: &mut TestAppContext) -> Stage<'_> {
    cx.executor().allow_parking();
    let home = Home::new();
    let (reader, platform) = (Some(home.reader()), home.platform.clone());
    let open: BTreeSet<Section> = Section::OPEN.into_iter().collect();
    let (panel, cx) = cx.add_window_view(|window, cx| {
        let mut panel =
            OvergitPanel::new(reader, platform, WeakEntity::new_invalid(), open, window, cx);
        let theme = ChromeTheme::of(Tone(0.086, 0.09, 0.102), Tone(0.922, 0.922, 0.941));
        panel.apply(&theme, cx);
        panel
    });
    cx.simulate_resize(size(px(320.0), px(800.0)));
    let shop = home.shop();
    panel.update_in(cx, |it, window, cx| {
        window.focus(&it.focus, cx);
        it.look_at(Some(shop), cx);
    });
    Stage { panel, home, cx }
}

impl Stage<'_> {
    fn until(&mut self, what: &str, mut is_so: impl FnMut(&OvergitPanel) -> bool) {
        let begun = Instant::now();
        loop {
            self.cx.run_until_parked();
            if self.panel.read_with(self.cx, |it, _| is_so(it)) {
                return;
            }
            let failed = self.read(|it| it.failed.clone());
            assert!(begun.elapsed() < Duration::from_secs(30), "in vain: {what} ({failed:?})");
            std::thread::sleep(Duration::from_millis(10));
            self.cx.executor().advance_clock(Duration::from_millis(100));
        }
    }

    fn read<R>(&mut self, read: impl FnOnce(&OvergitPanel) -> R) -> R {
        self.panel.read_with(self.cx, |it, _| read(it))
    }

    fn show(&mut self) {
        self.panel.update(self.cx, |it, cx| it.set_shown(true, cx));
        self.until("its history", |it| it.history().is_some() && !it.branches().is_empty());
    }

    fn work(&mut self, work: Work) {
        self.panel.update(self.cx, |it, cx| it.work(work, cx));
        self.until("the work done", |it| !it.is_doing());
    }

    fn branch(&mut self) -> Option<String> {
        self.read(|it| it.current_branch().map(str::to_owned))
    }
}

#[gpui::test]
fn nothing_is_read_off_screen_and_a_closed_section_never(cx: &mut TestAppContext) {
    let mut stage = open(cx);
    stage.cx.run_until_parked();
    assert!(stage.read(|it| it.read_log.is_empty() && it.overview.is_none()));
    stage.show();
    assert_eq!(
        stage.read(|it| it.read_log.clone()),
        [Section::Commits, Section::Branches, Section::Worktrees]
    );
    // Closed sections say only their headers.
    let stashes =
        stage.read(|it| it.rows.iter().filter(|r| **r == Row::Header(Section::Stashes)).count());
    assert_eq!(stashes, 1);
    assert!(stage.read(|it| it.sections.stashes.is_none()));
    // Opened, it is read then.
    stage.home.write("shop/README.md", "# Shop\n\nwip\n");
    stage.home.git(&["stash", "push", "--quiet", "--message=wip"]);
    stage.panel.update(stage.cx, |it, cx| it.toggle(Section::Stashes, cx));
    stage.until("the stash", |it| matches!(&it.sections.stashes, Some(Ok(s)) if s.len() == 1));
    // Off screen, a change in git's folders reads nothing.
    stage.panel.update(stage.cx, |it, cx| it.set_shown(false, cx));
    let before = stage.read(|it| it.read_log.len());
    stage.home.git(&["branch", "later"]);
    for _ in 0..10 {
        std::thread::sleep(Duration::from_millis(100));
        stage.cx.executor().advance_clock(Duration::from_millis(500));
        stage.cx.run_until_parked();
    }
    assert_eq!(stage.read(|it| it.read_log.len()), before);
}

#[gpui::test]
fn the_history_is_a_graph_and_a_commit_opens(cx: &mut TestAppContext) {
    let mut stage = open(cx);
    stage.show();
    let (subjects, lanes, merge_lanes) = stage.read(|it| {
        let history = it.history().unwrap();
        let subjects: Vec<String> = history.commits.iter().map(|c| c.subject.clone()).collect();
        (subjects, history.lanes, history.graph[0].outgoing.clone())
    });
    assert_eq!(subjects[0], "Merge branch 'fix'");
    assert_eq!(subjects.len(), 4);
    // The merge goes on into two lanes: main's and the fix's.
    assert_eq!((lanes, merge_lanes.len()), (2, 2));
    // The branches: main checked out, fix and idea beside it.
    let names: Vec<String> =
        stage.read(|it| it.branches().iter().map(|b| b.name.clone()).collect());
    assert!(names.contains(&"fix".into()) && names.contains(&"idea".into()), "{names:?}");
    assert_eq!(stage.branch().as_deref(), Some("main"));
    // j onto the first commit opens it below the list.
    stage.cx.simulate_keystrokes("j j");
    stage.until("its detail", |it| it.detail.is_some());
    let files = stage.read(|it| it.detail.as_ref().unwrap().files.len());
    assert_eq!(files, 1, "the merge brings fix.txt");
    stage.cx.simulate_keystrokes("escape");
    assert!(stage.read(|it| it.selected.is_none()));
}

#[gpui::test]
fn a_branch_checked_out_and_the_panel_follows(cx: &mut TestAppContext) {
    let mut stage = open(cx);
    stage.show();
    let idea = stage.read(|it| it.branches().iter().find(|b| b.name == "idea").cloned().unwrap());
    stage.panel.update(stage.cx, |it, cx| it.check_out(&idea, cx));
    stage.until("on idea", |it| it.current_branch() == Some("idea"));
    // From outside: a terminal's checkout is heard through git's folders.
    stage.home.git(&["checkout", "--quiet", "fix"]);
    stage.until("on fix", |it| it.current_branch() == Some("fix"));
    // A branch that isn't merged: git refuses, in its own words.
    stage.home.git(&["checkout", "--quiet", "-b", "loose"]);
    stage.home.write("shop/loose.txt", "x\n");
    stage.home.git(&["add", "--all"]);
    stage.home.git(&["commit", "--quiet", "--message=loose"]);
    stage.home.git(&["checkout", "--quiet", "main"]);
    stage.until("on main", |it| it.current_branch() == Some("main"));
    stage.work(Work::delete_branch("loose"));
    let failed = stage.read(|it| it.failed.clone()).unwrap_or_default();
    assert!(failed.contains("not fully merged"), "{failed}");
}

#[gpui::test]
fn a_push_to_a_bare_repository_sets_the_upstream(cx: &mut TestAppContext) {
    let mut stage = open(cx);
    stage.home.git_in("remote.git", &["init", "--quiet", "--bare"]);
    let remote = stage.home.path("remote.git");
    stage.home.git(&["remote", "add", "origin", remote.to_str().unwrap()]);
    stage.show();
    assert!(stage.read(|it| it.overview.clone().flatten().unwrap().tracking.upstream.is_none()));
    stage.panel.update_in(stage.cx, |it, window, cx| it.push(window, cx));
    stage.until("its upstream", |it| {
        it.overview.clone().flatten().and_then(|o| o.tracking.upstream).as_deref()
            == Some("origin/main")
    });
    let pushed = stage.home.git_in("remote.git", &["rev-parse", "main"]);
    assert_eq!(pushed, stage.home.git(&["rev-parse", "HEAD"]));
    // Ahead by one, then pushed to its upstream.
    stage.home.write("shop/more.txt", "more\n");
    stage.home.git(&["add", "--all"]);
    stage.home.git(&["commit", "--quiet", "--message=more"]);
    stage.until("ahead", |it| it.overview.clone().flatten().unwrap().tracking.ahead == 1);
    stage.panel.update_in(stage.cx, |it, window, cx| it.push(window, cx));
    stage.until("pushed", |it| {
        !it.is_doing() && it.overview.clone().flatten().unwrap().tracking.ahead == 0
    });
}

#[gpui::test]
fn a_merge_that_stopped_is_said_and_aborted(cx: &mut TestAppContext) {
    let mut stage = open(cx);
    stage.home.git(&["checkout", "--quiet", "idea"]);
    stage.home.write("shop/README.md", "# Idea\n");
    stage.home.git(&["commit", "--quiet", "--all", "--message=idea"]);
    stage.home.git(&["checkout", "--quiet", "main"]);
    stage.home.write("shop/README.md", "# Main\n");
    stage.home.git(&["commit", "--quiet", "--all", "--message=main"]);
    // It stops on the conflict: git's 1.
    let home = stage.home.platform.folders().path(Folder::Home).to_owned();
    let stopped = Command::new("git")
        .args(["merge", "idea"])
        .current_dir(stage.home.shop())
        .env("GIT_CONFIG_GLOBAL", home.join("no-config"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("HOME", &home)
        .output()
        .unwrap();
    assert!(!stopped.status.success());
    stage.show();
    let stopped = stage.read(|it| it.overview.clone().flatten().unwrap().in_progress);
    assert_eq!(stopped, Some(InProgress::Merge));
    stage.work(Work::abort(InProgress::Merge));
    stage.until("no longer merging", |it| {
        it.overview.clone().flatten().is_some_and(|o| o.in_progress.is_none())
    });
}

#[gpui::test]
fn a_folder_outside_a_repository_says_so(cx: &mut TestAppContext) {
    let mut stage = open(cx);
    stage.home.write("plain/notes.txt", "x\n");
    let plain = stage.home.path("plain");
    stage.panel.update(stage.cx, |it, cx| {
        it.look_at(Some(plain), cx);
        it.set_shown(true, cx);
    });
    stage.until("read", |it| it.overview.is_some());
    assert_eq!(stage.read(|it| it.overview.clone()), Some(None));
}

#[test]
fn what_in_gits_folders_is_heard() {
    let item = |path: &str| {
        Change::Item(Item {
            path: PathBuf::from(path),
            is_folder: false,
            created: false,
            removed: false,
            modified: true,
            renamed: false,
            metadata: false,
        })
    };
    assert!(counts(&item("/r/.git/refs/heads/main")));
    assert!(counts(&item("/r/.git/HEAD")));
    assert!(counts(&item("/r/.git/logs/HEAD")));
    assert!(!counts(&item("/r/.git/index")));
    assert!(!counts(&item("/r/.git/index.lock")));
    assert!(!counts(&item("/r/.git/objects/ab/cdef")));
}

/// A gh of the test's own that counts its calls in `calls.txt`.
#[cfg(unix)]
fn counting_gh(stage: &Stage<'_>) -> overterm_github::program::Gh {
    let (calls, list) = (stage.home.path("calls.txt"), stage.home.path("list.json"));
    stage.home.write(
        "list.json",
        r#"[{"number":7,"title":"Faster prices","headRefName":"fix","state":"OPEN","isDraft":false,"statusCheckRollup":[]}]"#,
    );
    let script = format!(
        "#!/bin/sh\necho \"$*\" >> '{}'\ncase \"$1 $2\" in\n\"pr list\") cat '{}' ;;\n*) exit 1 ;;\nesac\n",
        calls.display(),
        list.display()
    );
    stage.home.write("bin/gh", &script);
    use std::os::unix::fs::PermissionsExt as _;
    let path = stage.home.path("bin/gh");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    overterm_github::program::Gh::at(
        &stage.home.processes,
        path,
        &stage.home.platform.environment(),
    )
}

/// The pull requests, by a gh of the test's own that counts its calls: the
/// app's one list (every open one, then the newest of all), asked when the
/// section opens, then at most once a minute whatever moves in git's folders,
/// and at once on Refresh. A shell script: Unix's alone.
#[cfg(unix)]
#[gpui::test]
fn the_pull_requests_are_asked_of_gh_once_a_minute_at_most(cx: &mut TestAppContext) {
    let mut stage = open(cx);
    let calls = stage.home.path("calls.txt");
    let reader = stage.home.reader().with_gh(counting_gh(&stage));
    stage.panel.update(stage.cx, |it, _| it.set_reader(reader));
    stage.show();
    assert!(!calls.exists(), "a closed section asks nothing");
    stage.panel.update(stage.cx, |it, cx| it.toggle(Section::PullRequests, cx));
    stage.until("the list", |it| matches!(&it.sections.pulls, Some(Ok(p)) if p.len() == 1));
    assert!(stage.read(|it| it.rows.contains(&Row::Pull(0))));
    let asked = || std::fs::read_to_string(&calls).unwrap_or_default().lines().count();
    assert_eq!(asked(), 2, "the open ones, then the newest");
    // A commit moves a ref: git is read again, gh isn't.
    let before = stage.read(|it| it.read_log.len());
    stage.home.git(&["commit", "--quiet", "--allow-empty", "--message=more"]);
    stage.until("read again", |it| it.read_log.len() > before);
    assert_eq!(asked(), 2);
    // Closed and opened again: what the app keeps, no gh.
    stage.panel.update(stage.cx, |it, cx| it.toggle(Section::PullRequests, cx));
    stage.panel.update(stage.cx, |it, cx| it.toggle(Section::PullRequests, cx));
    let before = stage.read(|it| it.read_log.len());
    stage.until("read again", |it| it.read_log.len() > before);
    assert_eq!(asked(), 2);
    // Refresh asks gh at once.
    stage.panel.update(stage.cx, |it, cx| it.refresh(cx));
    stage.until("refreshed", |_| asked() == 4);
}

/// The list is the app's: another window's Overgit, a worktree of the same
/// repository, finds it kept and asks gh nothing.
#[cfg(unix)]
#[gpui::test]
fn every_worktree_of_a_repository_reads_one_list(cx: &mut TestAppContext) {
    let mut stage = open(cx);
    let calls = stage.home.path("calls.txt");
    let reader = stage.home.reader().with_gh(counting_gh(&stage));
    stage.panel.update(stage.cx, |it, _| it.set_reader(reader.clone()));
    stage.panel.update(stage.cx, |it, cx| it.toggle(Section::PullRequests, cx));
    stage.show();
    stage.until("the list", |it| matches!(&it.sections.pulls, Some(Ok(p)) if p.len() == 1));
    let asked = || std::fs::read_to_string(&calls).unwrap_or_default().lines().count();
    assert_eq!(asked(), 2);
    let shop = stage.home.shop();
    let other = stage.home.path("shop-idea");
    stage.home.git(&["worktree", "add", "--quiet", other.to_str().unwrap(), "idea"]);
    let (main, linked) = futures::executor::block_on(async {
        (reader.repository(&shop).await, reader.repository(&other).await)
    });
    assert_eq!(main, linked, "one repository, one key");
    let lists = stage.read(|it| it.lists.clone());
    let read =
        futures::executor::block_on(reader.pull_list(&lists, &other, &linked.unwrap(), false));
    assert_eq!((read.list.len(), read.is_fresh), (1, false));
    assert_eq!(asked(), 2, "kept: no gh");
}

/// A worktree whose branch has a note says so; the note is the window's to know.
#[gpui::test]
fn a_worktree_says_that_its_branch_has_a_note(cx: &mut TestAppContext) {
    let mut stage = open(cx);
    stage.show();
    stage.until("the worktrees", |it| it.sections.worktrees.is_some());
    assert!(stage.cx.debug_bounds("note of main").is_none());
    stage.panel.update(stage.cx, |it, cx| {
        let path = it.sections.worktrees.as_ref().unwrap().as_ref().unwrap()[0].path.clone();
        let note = overterm_window::BranchNote {
            file: "main.md".into(),
            open: vec!["round".into()],
            says: "Branch note — 1 open task".into(),
            in_strip: true,
        };
        it.notes.insert(path, note);
        cx.notify();
    });
    stage.cx.run_until_parked();
    assert!(stage.cx.debug_bounds("note of main").is_some());
}

/// `line`, from main: commits a, b, c.
fn on_line(stage: &mut Stage<'_>) {
    stage.home.git(&["checkout", "--quiet", "-b", "line"]);
    for name in ["a", "b", "c"] {
        stage.home.write(&format!("shop/{name}.txt"), &format!("{name}\n"));
        stage.home.git(&["add", "--all"]);
        stage.home.git(&["commit", "--quiet", &format!("--message={name}")]);
    }
    stage.show();
    stage.until("on line", |it| it.current_branch() == Some("line"));
    stage.until("its commits", |it| it.history().is_some_and(|h| h.commits[0].subject == "c"));
}

fn commit(stage: &mut Stage<'_>, subject: &str) -> overterm_git::log::Commit {
    stage.read(|it| {
        it.history().unwrap().commits.iter().find(|c| c.subject == subject).cloned().unwrap()
    })
}

fn subjects(stage: &Stage<'_>) -> Vec<String> {
    let log = stage.home.git(&["log", "--format=%s", "-4"]);
    log.lines().map(str::to_owned).collect()
}

#[gpui::test]
fn an_earlier_commit_reworded_in_its_field(cx: &mut TestAppContext) {
    let mut stage = open(cx);
    on_line(&mut stage);
    let b = commit(&mut stage, "b");
    let line = stage.read(|it| it.branch_line());
    let (squashes, older) = crate::editing::offers(&b, &line, true).unwrap();
    assert!(squashes, "a is its parent");
    assert_eq!(older[0].subject, "a");
    stage.panel.update_in(stage.cx, |it, window, cx| {
        it.edit_history(b.clone(), HistoryEdit::Reword, window, cx);
    });
    stage.until("the field", |it| it.rewording.is_some());
    let asked = stage.read(|it| it.rewording.as_ref().unwrap().plan.asked.clone());
    assert_eq!(asked.0, format!("Reword {} on line?", b.short));
    assert!(asked.1.contains("2 commits are made again"), "{}", asked.1);
    let field = stage.read(|it| it.rewording.as_ref().unwrap().field.clone());
    assert_eq!(field.read_with(stage.cx, |it, _| it.text().to_owned()), "b");
    field.update(stage.cx, |it, cx| it.set_text("b, better", cx));
    stage.panel.update(stage.cx, |it, cx| it.reword(cx));
    stage.until("rewritten", |it| !it.is_doing() && it.rewording.is_none());
    assert_eq!(subjects(&stage)[..3], ["c", "b, better", "a"]);
    assert_eq!(stage.read(|it| it.failed.clone()), None);
}

#[gpui::test]
fn fixed_up_squashed_and_dropped_each_by_its_todo(cx: &mut TestAppContext) {
    let mut stage = open(cx);
    on_line(&mut stage);
    let reader = stage.home.reader();
    let shop = stage.home.shop();
    let edit = |stage: &mut Stage<'_>, subject: &str, edit: HistoryEdit| {
        let commit = commit(stage, subject);
        let plan = futures::executor::block_on(reader.edit_plan(&shop, &commit, &edit, "line"));
        let plan = plan.unwrap();
        let message = (edit == HistoryEdit::SquashIntoParent).then(|| "a and b\n".to_owned());
        stage.panel.update(stage.cx, |it, cx| it.run_edit(commit, edit, plan, message, cx));
        stage.until("rewritten", |it| !it.is_doing());
        assert_eq!(stage.read(|it| it.failed.clone()), None);
        let head = subjects(stage)[0].clone();
        stage.until("read again", |it| it.history().is_some_and(|h| h.commits[0].subject == head));
    };
    let a = commit(&mut stage, "a").sha;
    edit(&mut stage, "c", HistoryEdit::Fixup { into: a });
    assert_eq!(subjects(&stage)[..2], ["b", "a"]);
    assert!(stage.home.git(&["show", "--name-only", "--format=", "HEAD~1"]).contains("c.txt"));
    edit(&mut stage, "b", HistoryEdit::SquashIntoParent);
    assert_eq!(subjects(&stage)[0], "a and b");
    edit(&mut stage, "a and b", HistoryEdit::Drop);
    assert_eq!(subjects(&stage)[0], "Merge branch 'fix'");
}

#[gpui::test]
fn a_merge_after_it_is_refused_not_flattened(cx: &mut TestAppContext) {
    let mut stage = open(cx);
    stage.show();
    let two = commit(&mut stage, "two");
    stage.panel.update_in(stage.cx, |it, window, cx| {
        it.edit_history(two.clone(), HistoryEdit::Drop, window, cx);
    });
    stage.until("refused", |it| it.failed.is_some());
    let failed = stage.read(|it| it.failed.clone().unwrap());
    assert!(failed.contains("A merge comes after it"), "{failed}");
    assert_eq!(subjects(&stage)[0], "Merge branch 'fix'");
}

/// s1 on main, s2 on s1; then s1 moves on: s2 needs a restack.
fn stacked(stage: &mut Stage<'_>) {
    let commit = |stage: &mut Stage<'_>, name: &str| {
        stage.home.write(&format!("shop/{name}.txt"), &format!("{name}\n"));
        stage.home.git(&["add", "--all"]);
        stage.home.git(&["commit", "--quiet", &format!("--message={name}")]);
    };
    stage.home.git(&["checkout", "--quiet", "-b", "s1"]);
    commit(stage, "one on s1");
    stage.home.git(&["checkout", "--quiet", "-b", "s2"]);
    commit(stage, "one on s2");
    // As gh-stack and git-town say a branch's parent.
    stage.home.git(&["config", "branch.s2.gh-merge-base", "s1"]);
    stage.home.git(&["checkout", "--quiet", "s1"]);
    commit(stage, "two on s1");
    stage.home.git(&["checkout", "--quiet", "main"]);
    stage.show();
    stage.until("the stack", |it| it.sections.stacks.iter().any(|s| s.needs_restack()));
}

#[gpui::test]
fn a_stack_is_drawn_and_restacked_bottom_up(cx: &mut TestAppContext) {
    let mut stage = open(cx);
    stacked(&mut stage);
    let stack = stage.read(|it| it.sections.stacks[0].clone());
    assert_eq!(stack.trunk, "main");
    assert_eq!(stack.branches(), ["s1", "s2"]);
    assert!(stage.read(|it| it.rows.contains(&Row::Stack(0))));
    assert!(stage.read(|it| it.rows.contains(&Row::StackBranch(0, 1))));
    assert!(stage.cx.debug_bounds("needs restack s2").is_some());
    let (reader, shop) = (stage.home.reader(), stage.home.shop());
    let ready =
        futures::executor::block_on(reader.restack_plan(&shop, &stack, Vec::new(), Vec::new()));
    let crate::stacks::Prepared::Ready(ready) = ready else { panic!("refused") };
    assert_eq!(ready.question.title, "Restack s1's stack?");
    assert!(ready.question.detail.contains("• s2 onto s1"), "{}", ready.question.detail);
    assert_eq!(ready.question.typed_name, None, "nothing pushed");
    stage.panel.update(stage.cx, |it, cx| it.run_restack(*ready, cx));
    stage.until("restacked", |it| !it.is_doing());
    let said = stage.read(|it| it.said.clone()).unwrap_or_default();
    assert!(said.starts_with("Restacked 1 branch"), "{said}");
    stage.home.git(&["merge-base", "--is-ancestor", "s1", "s2"]);
    stage.until("no restack needed", |it| it.sections.stacks.iter().all(|s| !s.needs_restack()));
}

#[gpui::test]
fn a_restack_refuses_a_checkout_with_changes_or_an_agent(cx: &mut TestAppContext) {
    let mut stage = open(cx);
    stacked(&mut stage);
    let stack = stage.read(|it| it.sections.stacks[0].clone());
    let s2 = stage.home.path("shop-s2");
    stage.home.git(&["worktree", "add", "--quiet", s2.to_str().unwrap(), "s2"]);
    stage.home.write("shop-s2/one on s2.txt", "changed\n");
    let (reader, shop) = (stage.home.reader(), stage.home.shop());
    let plan =
        |busy| futures::executor::block_on(reader.restack_plan(&shop, &stack, Vec::new(), busy));
    let crate::stacks::Prepared::Refused { title, words } = plan(Vec::new()) else {
        panic!("not refused")
    };
    assert_eq!(title, "Restack refused");
    assert!(words.contains("s2 has uncommitted changes"), "{words}");
    stage.home.git_in("shop-s2", &["checkout", "--quiet", "--", "."]);
    let busy = vec![(s2.clone(), "Claude Code (tab “s2”)".to_owned())];
    let crate::stacks::Prepared::Refused { words, .. } = plan(busy) else { panic!("not refused") };
    assert!(words.contains("where Claude Code (tab “s2”) is working"), "{words}");
}

#[gpui::test]
fn push_stack_publishes_each_branch_to_a_bare_repository(cx: &mut TestAppContext) {
    let mut stage = open(cx);
    stage.home.git_in("remote.git", &["init", "--quiet", "--bare"]);
    let remote = stage.home.path("remote.git");
    stage.home.git(&["remote", "add", "origin", remote.to_str().unwrap()]);
    stacked(&mut stage);
    let stack = stage.read(|it| it.sections.stacks[0].clone());
    let branches = stage.read(|it| it.branches().to_vec());
    let (reader, shop) = (stage.home.reader(), stage.home.shop());
    let (pushes, skipped) = futures::executor::block_on(reader.push_plan(&shop, &stack, branches));
    assert!(skipped.is_empty());
    assert_eq!(pushes.iter().map(|it| it.branch.as_str()).collect::<Vec<_>>(), ["s1", "s2"]);
    assert!(pushes.iter().all(|it| !it.forced), "nothing to replace yet");
    stage.panel.update(stage.cx, |it, cx| it.run_push_stack(pushes, cx));
    stage.until("pushed", |it| !it.is_doing());
    let said = stage.read(|it| it.said.clone()).unwrap_or_default();
    assert!(said.starts_with("Pushed 2 branches"), "{said}");
    for branch in ["s1", "s2"] {
        assert_eq!(
            stage.home.git_in("remote.git", &["rev-parse", branch]),
            stage.home.git(&["rev-parse", branch])
        );
    }
}
