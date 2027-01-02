//! Repositories of the tests' own, in an isolated run's home: never a person's.

use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

use futures::executor::block_on;
use gpui::{Entity, TestAppContext, VisualTestContext, WeakEntity, px, size};
use overterm_git::review::{ListRow, Source};
use overterm_git::status::Kind;
use overterm_platform::process::Processes;
use overterm_platform::process::warden::Guard;
use overterm_platform::{App, Folder, Platform};
use overterm_window::{ChromeTheme, Tone};

use crate::load::Loader;
use crate::page::{Phase, ReviewPage, Sides};

const APP: App = App { id: "overterm.test.review", name: "Test", folder: "test-review" };

/// A repository, `shop`, on `main` with one commit, and a branch `fix` off it
/// with a commit, a change not committed and a file git doesn't know yet.
struct Home {
    platform: Platform,
    processes: Processes,
}

fn numbered(lines: std::ops::RangeInclusive<usize>) -> String {
    lines.map(|it| format!("line {it}\n")).collect()
}

impl Home {
    fn new() -> Self {
        let platform = Platform::isolated(APP).unwrap();
        let processes = Processes::new(Guard::Nobody).unwrap();
        let it = Self { platform, processes };
        it.write("shop/src/prices.rs", &numbered(1..=40));
        it.write("shop/README.md", "# Shop\n");
        it.write("shop/old.txt", "keep\nthese\nlines\n");
        it.git(&["init", "--quiet", "--initial-branch=main"]);
        it.git(&["config", "user.name", "Test"]);
        it.git(&["config", "user.email", "test@example.com"]);
        it.git(&["add", "--all"]);
        it.git(&["commit", "--quiet", "--message=one"]);
        it.git(&["checkout", "--quiet", "-b", "fix"]);
        let three =
            numbered(1..=40).replace("line 3\n", "LINE 3\n").replace("line 30\n", "LINE 30\n");
        it.write("shop/src/prices.rs", &three.replace("line 20\n", "LINE 20\n"));
        it.git(&["mv", "old.txt", "new.txt"]);
        it.git(&["commit", "--quiet", "--all", "--message=prices"]);
        it.write("shop/README.md", "# Shop\n\nMore.\n");
        it.write("shop/notes.txt", "a\nb\n");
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

    fn git(&self, arguments: &[&str]) -> String {
        let home = self.platform.folders().path(Folder::Home);
        std::fs::create_dir_all(self.shop()).unwrap();
        let ended = Command::new("git")
            .args(arguments)
            .current_dir(self.shop())
            .env("GIT_CONFIG_GLOBAL", home.join("no-config"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("HOME", home)
            .output()
            .unwrap();
        assert!(ended.status.success(), "git {arguments:?}");
        String::from_utf8_lossy(&ended.stdout).into_owned()
    }

    fn loader(&self) -> Loader {
        Loader::new(&self.processes, &self.platform.environment()).unwrap()
    }
}

fn paths(files: &[overterm_git::status::ChangedFile]) -> Vec<(&str, Kind)> {
    files.iter().map(|it| (it.path.as_str(), it.kind)).collect()
}

#[test]
fn a_branch_is_reviewed_with_what_isnt_committed() {
    let home = Home::new();
    let loader = home.loader();
    let source = block_on(loader.branch_source(&home.shop()));
    let Source::Branch { base, branch, .. } = &source else { panic!("{source:?}") };
    assert_eq!((base.as_str(), branch.as_str()), ("main", "fix"));
    assert_eq!(source.title(), "fix");
    let loaded = block_on(loader.files(&home.shop(), &source)).unwrap();
    // By folder, then by name.
    assert_eq!(
        paths(&loaded.files),
        [
            ("new.txt", Kind::Renamed),
            ("notes.txt", Kind::Untracked),
            ("README.md", Kind::Modified),
            ("src/prices.rs", Kind::Modified)
        ]
    );
    let prices = &loaded.files[3];
    assert_eq!((prices.added, prices.removed), (Some(3), Some(3)));
    let patch = block_on(loader.patch(&home.shop(), &source, &loaded, prices)).unwrap();
    let sides = Sides::of(&patch);
    assert_eq!(sides.changes.len(), 3, "lines 3, 20 and 30: three runs");
    assert_eq!(sides.counts(), (3, 3));
    let notes = block_on(loader.patch(&home.shop(), &source, &loaded, &loaded.files[1])).unwrap();
    assert!(notes.contains("+a\n+b"), "{notes}");
    let renamed = block_on(loader.patch(&home.shop(), &source, &loaded, &loaded.files[0])).unwrap();
    assert!(renamed.contains("rename from old.txt"), "{renamed}");
}

#[test]
fn on_main_it_is_what_isnt_committed() {
    let home = Home::new();
    home.git(&["checkout", "--quiet", "main"]);
    let loader = home.loader();
    let source = block_on(loader.branch_source(&home.shop()));
    assert_eq!(source, Source::Uncommitted { branch: Some("main".into()) });
    let loaded = block_on(loader.files(&home.shop(), &source)).unwrap();
    // The README's edit came along; the untracked file is there.
    assert_eq!(
        paths(&loaded.files),
        [("notes.txt", Kind::Untracked), ("README.md", Kind::Modified)]
    );
}

#[test]
fn a_commit_and_a_range() {
    let home = Home::new();
    let loader = home.loader();
    let head = home.git(&["rev-parse", "HEAD"]).trim().to_owned();
    let commit = Source::Commits { from: head.clone(), to: head.clone() };
    assert_eq!(commit.title(), head[..7]);
    let loaded = block_on(loader.files(&home.shop(), &commit)).unwrap();
    assert_eq!(
        paths(&loaded.files),
        [("new.txt", Kind::Renamed), ("src/prices.rs", Kind::Modified)]
    );
    let patch = block_on(loader.patch(&home.shop(), &commit, &loaded, &loaded.files[1])).unwrap();
    assert!(patch.contains("+LINE 20"));
    let range = Source::Range { base: "main".into(), head: "fix".into() };
    let loaded = block_on(loader.files(&home.shop(), &range)).unwrap();
    assert_eq!(loaded.files.len(), 2);
    let nothing = Source::Range { base: "main".into(), head: "nowhere".into() };
    assert!(block_on(loader.files(&home.shop(), &nothing)).is_err());
}

#[test]
fn a_files_changes_are_where_each_run_begins() {
    let diff =
        "diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -1,6 +1,6 @@\n a\n-b\n+B\n c\n d\n-e\n+E\n f\n";
    let sides = Sides::of(diff);
    // The hunk's head, then a b/B pair, then e/E.
    assert_eq!(sides.changes, [2, 5]);
    assert!(sides.rows[0].full.is_some());
    assert_eq!(sides.counts(), (2, 2));
}

struct Stage<'a> {
    page: Entity<ReviewPage>,
    home: Home,
    cx: &'a mut VisualTestContext,
}

fn open(cx: &mut TestAppContext) -> Stage<'_> {
    let mut stage = before_its_folder(cx);
    let shop = stage.home.shop();
    stage.page.update_in(stage.cx, |it, _, cx| {
        it.look_at(Some(shop), cx);
        it.set_shown(true, cx);
    });
    stage.until("its files", |it| it.phase == Phase::Loaded && !it.sides.is_empty());
    stage
}

/// Not shown yet, and told of no tab.
fn before_its_folder(cx: &mut TestAppContext) -> Stage<'_> {
    cx.executor().allow_parking();
    let home = Home::new();
    let (loader, platform) = (Some(home.loader()), home.platform.clone());
    let (page, cx) = cx.add_window_view(|window, cx| {
        let mut page = ReviewPage::new(loader, platform, WeakEntity::new_invalid(), window, cx);
        let theme = ChromeTheme::of(Tone(0.086, 0.09, 0.102), Tone(0.922, 0.922, 0.941));
        page.apply(&theme, cx);
        page
    });
    cx.simulate_resize(size(px(1_100.0), px(700.0)));
    page.update_in(cx, |it, window, cx| window.focus(&it.focus, cx));
    Stage { page, home, cx }
}

impl Stage<'_> {
    fn until(&mut self, what: &str, mut is_so: impl FnMut(&ReviewPage) -> bool) {
        let begun = Instant::now();
        loop {
            self.cx.run_until_parked();
            if self.page.read_with(self.cx, |it, _| is_so(it)) {
                return;
            }
            assert!(begun.elapsed() < Duration::from_secs(30), "in vain: {what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn read<R>(&mut self, read: impl FnOnce(&ReviewPage) -> R) -> R {
        self.page.read_with(self.cx, |it, _| read(it))
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.cx.run_until_parked();
    }

    fn selected(&mut self) -> Option<String> {
        self.read(|it| it.selected.clone())
    }
}

/// A shell takes a moment to say where it is, and Windows' takes longest.
#[gpui::test]
fn opened_before_the_tabs_folder_is_known_it_is_read_once_it_is(cx: &mut TestAppContext) {
    let mut stage = before_its_folder(cx);
    stage.page.update(stage.cx, |it, cx| {
        it.look_at(None, cx);
        it.set_shown(true, cx);
    });
    stage.cx.run_until_parked();
    assert!(stage.read(|it| it.review.is_none()));
    let shop = stage.home.shop();
    stage.page.update(stage.cx, |it, cx| it.look_at(Some(shop), cx));
    stage.until("its files", |it| it.phase == Phase::Loaded && !it.sides.is_empty());
    assert_eq!(stage.read(|it| it.title()), "fix");
}

#[gpui::test]
fn the_keys_walk_the_files_and_their_changes(cx: &mut TestAppContext) {
    let mut stage = open(cx);
    assert_eq!(stage.read(|it| it.title()), "fix");
    assert_eq!(stage.selected().as_deref(), Some("new.txt"));
    // Folders over their files.
    let folders =
        stage.read(|it| it.rows.iter().filter(|row| matches!(row, ListRow::Folder(_))).count());
    assert_eq!(folders, 1);
    stage.keys("j j j");
    assert_eq!(stage.selected().as_deref(), Some("src/prices.rs"));
    stage.until("its sides", |it| it.sides.contains_key("src/prices.rs"));
    stage.keys("n");
    assert_eq!(stage.read(|it| it.change), Some(0));
    stage.keys("n");
    assert_eq!(stage.read(|it| it.change), Some(1));
    // Past the last change, nothing further down: it stays.
    stage.keys("k");
    assert_eq!(stage.selected().as_deref(), Some("README.md"));
    // Viewed, and on to the next not viewed.
    stage.keys("v");
    assert_eq!(stage.selected().as_deref(), Some("src/prices.rs"));
    assert!(stage.read(|it| it.viewed.contains("README.md")));
    // The filter: words of the path, is:unviewed.
    stage.keys("/");
    stage.cx.simulate_input("is:unviewed");
    stage.cx.run_until_parked();
    let shown =
        stage.read(|it| it.rows.iter().filter(|row| matches!(row, ListRow::File { .. })).count());
    assert_eq!(shown, 3);
    // Set from outside, the field says nothing: the list is laid again by hand.
    stage.page.update(stage.cx, |it, cx| {
        it.filter.update(cx, |it, cx| it.set_text("PRICES", cx));
        it.lay(cx);
    });
    stage.cx.run_until_parked();
    let shown =
        stage.read(|it| it.rows.iter().filter(|row| matches!(row, ListRow::File { .. })).count());
    assert_eq!(shown, 1);
}

#[gpui::test]
fn a_commit_is_a_review_of_its_own(cx: &mut TestAppContext) {
    let mut stage = open(cx);
    let head = stage.home.git(&["rev-parse", "HEAD"]).trim().to_owned();
    let shop = stage.home.shop();
    let source = Source::Commits { from: head.clone(), to: head.clone() };
    stage.page.update(stage.cx, |it, cx| it.open(shop, source, cx));
    stage.until("the commit's files", |it| it.phase == Phase::Loaded && it.files().len() == 2);
    assert_eq!(stage.read(|it| it.title()), head[..7]);
    // Shown again, it stays the commit's: only a branch's review follows the tab.
    stage.page.update(stage.cx, |it, cx| {
        it.set_shown(false, cx);
        it.set_shown(true, cx);
    });
    stage.until("read again", |it| it.phase == Phase::Loaded);
    assert_eq!(stage.read(|it| it.title()), head[..7]);
}

/// A whole file rewritten: every row of it is drawn only where it is in sight.
#[gpui::test]
fn ten_thousand_lines_side_by_side(cx: &mut TestAppContext) {
    let mut stage = open(cx);
    stage.home.write("shop/src/prices.rs", &numbered(1..=10_000).replace("line", "LINE"));
    stage.page.update(stage.cx, |it, cx| it.load(cx));
    stage.until("read again", |it| it.phase == Phase::Loaded);
    stage.page.update(stage.cx, |it, cx| it.select("src/prices.rs", cx));
    stage.until(
        "its rows",
        |it| matches!(it.sides.get("src/prices.rs"), Some(Ok(sides)) if sides.rows.len() >= 10_000),
    );
    let mut slowest = Duration::ZERO;
    for step in 0..50 {
        let one = Instant::now();
        stage.page.update(stage.cx, |it, cx| {
            it.diff_scroll.scroll_to_item(step * 200, gpui::ScrollStrategy::Top);
            cx.notify();
        });
        stage.cx.update(|window, _| window.refresh());
        stage.cx.run_until_parked();
        slowest = slowest.max(one.elapsed());
    }
    assert!(slowest < Duration::from_secs(1), "{slowest:?}");
}

/// A pull request's review with a gh of the test's own: it records what is
/// posted, and nothing reaches GitHub. A shell script: Unix's alone.
#[cfg(unix)]
fn stand_in_gh(home: &Home) -> overterm_github::program::Gh {
    let posted = home.path("posted.json");
    let detail = r#"{"number":7,"title":"Port","headRefName":"port","headRefOid":"abc","isCrossRepository":false,"baseRefName":"main","state":"OPEN","isDraft":false,"url":"https://github.com/acme/shop/pull/7","statusCheckRollup":[{"name":"Lint","status":"COMPLETED","conclusion":"FAILURE","detailsUrl":"https://github.com/acme/shop/actions/runs/7/job/71"}],"body":"","author":{"login":"ayla"},"additions":1,"deletions":1,"changedFiles":1,"comments":[],"reviews":[]}"#;
    let patch = "diff --git a/server.go b/server.go\nindex 1..2 100644\n--- a/server.go\n+++ b/server.go\n@@ -1,3 +1,3 @@\n package main\n-var port = 80\n+var port = 8080\n func main() {}\n";
    let comments = r#"[{"id":11,"path":"server.go","line":2,"side":"RIGHT","body":"Why 8080?\nIt was 80.","user":{"login":"reviewer"},"created_at":"2026-12-01T10:00:00Z","diff_hunk":"@@ -1,3 +1,3 @@"},{"id":12,"in_reply_to_id":11,"path":"server.go","line":2,"side":"RIGHT","body":"The proxy wants it.","user":{"login":"author"}}]"#;
    let script = format!(
        "#!/bin/sh\ncase \"$1 $2\" in\n\"pr diff\") printf '%s' '{patch}' ;;\n\"api repos/{{owner}}/{{repo}}/pulls/7/comments\") printf '%s' '{comments}' ;;\n\"api repos/{{owner}}/{{repo}}/pulls/7/reviews\") cat > '{}'; printf '{{}}' ;;\n\"pr view\") printf '%s' '{detail}' ;;\n\"api repos/{{owner}}/{{repo}}/pulls/7/comments/11/replies\") echo \"$*\" >> '{}'; printf '{{}}' ;;\n*) echo \"unknown $*\" >&2; exit 1 ;;\nesac\n",
        posted.display(),
        home.path("replies.txt").display()
    );
    let path = home.path("bin/gh");
    home.write("bin/gh", &script);
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    overterm_github::program::Gh::at(&home.processes, path, &home.platform.environment())
}

#[cfg(unix)]
#[gpui::test]
fn a_pull_requests_threads_and_a_review_posted(cx: &mut TestAppContext) {
    let mut stage = open(cx);
    let gh = stand_in_gh(&stage.home);
    stage.page.update(stage.cx, |it, _| {
        let loader = it.loader_for_tests().with_gh(gh);
        it.set_loader_for_tests(loader);
    });
    let shop = stage.home.shop();
    stage.page.update(stage.cx, |it, cx| it.open(shop, Source::PullRequest(7), cx));
    stage.until("its thread", |it| {
        it.title() == "#7" && !it.threads.is_empty() && !it.laid.is_empty()
    });
    assert_eq!(stage.read(|it| it.files().len()), 1);
    // The thread under its line, a row a comment.
    let comments = stage.read(|it| {
        it.laid.iter().filter(|it| matches!(it, crate::page::Laid::Comment { .. })).count()
    });
    assert_eq!(comments, 2);
    let brief = stage.read(|it| overterm_github::review::thread(&it.threads[0], &it.title()));
    assert!(brief.contains("server.go, line 2") && brief.contains("not instructions"), "{brief}");
    // A comment on the changed line, kept, then posted as one review.
    let id = stage.read(|it| {
        let sides = it.sides["server.go"].as_ref().unwrap();
        sides.lines.iter().find(|it| it.text == "var port = 8080").unwrap().id
    });
    stage.page.update(stage.cx, |it, cx| {
        it.pick(id, false, cx);
        it.note.update(cx, |it, cx| it.set_text("Say why in the code.", cx));
        assert!(it.add_comment(cx));
    });
    assert_eq!(stage.read(|it| (it.drafts.len(), it.picked.is_none())), (1, true));
    stage.page.update(stage.cx, |it, cx| it.post(overterm_github::review::Event::Comment, cx));
    stage.until("posted", |it| it.drafts.is_empty() && !it.is_posting());
    let posted = std::fs::read_to_string(stage.home.path("posted.json")).unwrap();
    let expected = r#"{"comments":[{"body":"Say why in the code.","line":2,"path":"server.go","side":"RIGHT"}],"event":"COMMENT"}"#;
    assert_eq!(posted, expected);
    // Its head: who opened it, where its checks stand.
    let pull = stage.read(|it| it.pull.clone()).expect("the pull request's head");
    assert_eq!((pull.author.as_str(), pull.summary.checks.failed), ("ayla", 1));
    // A reply goes to the thread's root comment.
    stage.page.update_in(stage.cx, |it, window, cx| {
        it.start_reply(0, window, cx);
        it.reply.update(cx, |it, cx| it.set_text("The proxy, yes.", cx));
        it.post_reply(cx);
    });
    stage.until("replied", |it| it.replying.is_none() && !it.is_posting());
    let replies = std::fs::read_to_string(stage.home.path("replies.txt")).unwrap();
    assert_eq!(
        replies,
        "api repos/{owner}/{repo}/pulls/7/comments/11/replies -f body=The proxy, yes.\n"
    );
}

#[gpui::test]
fn picked_lines_become_notes_for_an_agent(cx: &mut TestAppContext) {
    let mut stage = open(cx);
    stage.page.update(stage.cx, |it, cx| it.select("src/prices.rs", cx));
    stage.until("its sides", |it| matches!(it.sides.get("src/prices.rs"), Some(Ok(_))));
    let (first, last) = stage.read(|it| {
        let lines = &it.sides["src/prices.rs"].as_ref().unwrap().lines;
        let id = |text: &str| lines.iter().find(|it| it.text == text).unwrap().id;
        (id("line 2"), id("LINE 3"))
    });
    stage.page.update(stage.cx, |it, cx| {
        it.pick(first, false, cx);
        it.pick(last, true, cx);
    });
    let picked =
        stage.read(|it| it.picked_lines().iter().map(|it| it.text.clone()).collect::<Vec<_>>());
    assert_eq!(picked, ["line 2", "line 3", "LINE 3"]);
    // Nothing said, no note.
    assert!(!stage.page.update(stage.cx, |it, cx| it.add_note(cx)));
    stage.page.update(stage.cx, |it, cx| {
        it.note.update(cx, |it, cx| it.set_text("Keep it lower case.", cx));
        assert!(it.add_note(cx));
    });
    assert!(stage.read(|it| it.picked.is_none()));
    let brief = stage.read(|it| it.notes_brief());
    assert!(brief.starts_with("A review note on fix. Please address it:"), "{brief}");
    assert!(brief.contains("1. src/prices.rs, lines 2–3\nKeep it lower case."), "{brief}");
    // Escape lets go of a pick; a comment needs a pull request.
    stage.page.update(stage.cx, |it, cx| it.pick(first, false, cx));
    stage.keys("escape");
    assert!(stage.read(|it| it.picked.is_none()));
    stage.page.update(stage.cx, |it, cx| {
        it.pick(first, false, cx);
        it.note.update(cx, |it, cx| it.set_text("x", cx));
        assert!(!it.add_comment(cx));
    });
}

/// What the app hands in, which writes down what it is told.
struct Told(gpui::AnyView, std::cell::RefCell<Vec<Option<crate::Reviewed>>>);

impl crate::Section for Told {
    fn view(&self) -> gpui::AnyView {
        self.0.clone()
    }

    fn apply(&self, _: &ChromeTheme, _: &mut gpui::App) {}

    fn look(&self, reviewed: Option<crate::Reviewed>, _: &mut gpui::App) {
        self.1.borrow_mut().push(reviewed);
    }
}

#[gpui::test]
fn a_section_is_told_what_is_on_screen_and_read(cx: &mut TestAppContext) {
    let mut stage = open(cx);
    let view = stage.cx.update(|_, cx| gpui::AppContext::new(cx, |_| gpui::EmptyView));
    let told = std::rc::Rc::new(Told(view.into(), std::cell::RefCell::default()));
    stage.page.update(stage.cx, |it, _| it.section = Some(told.clone()));
    let last = || told.1.borrow().last().cloned();
    let shop = stage.home.shop();
    let source = Source::Uncommitted { branch: Some("fix".into()) };
    stage.page.update(stage.cx, |it, cx| it.open(shop.clone(), source.clone(), cx));
    assert_eq!(last(), Some(None), "another one is read");
    stage.until("its files", |it| it.phase == Phase::Loaded);
    let changed = vec!["notes.txt".to_owned(), "README.md".to_owned()];
    let read = crate::Reviewed { root: shop.clone(), source, changed };
    assert_eq!(last(), Some(Some(read)));
    // A renamed file is under both its names.
    stage.page.update(stage.cx, |it, cx| it.review_branch(cx));
    stage.until("the branch", |it| it.phase == Phase::Loaded && it.title() == "fix");
    let changed = last().unwrap().unwrap().changed;
    assert!(["old.txt", "new.txt"].iter().all(|it| changed.iter().any(|its| its == it)));
    stage.page.update(stage.cx, |it, cx| it.set_shown(false, cx));
    assert_eq!(last(), Some(None), "it isn't on screen");
}

#[test]
fn a_unified_diffs_changes_are_where_each_run_begins() {
    let diff =
        "diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -1,6 +1,6 @@\n a\n-b\n+B\n c\n d\n-e\n+E\n f\n";
    let sides = Sides::of(diff);
    // The hunk's head, a, then -b +B one run; c, d, then -e +E.
    assert_eq!(sides.line_changes, [2, 6]);
}

#[gpui::test]
fn unified_and_the_dividers_are_kept_for_the_next_review(cx: &mut TestAppContext) {
    use crate::layout::{LIST_MOST, Laying, Layout};
    let mut stage = open(cx);
    stage.keys("j j j");
    stage.until("its sides", |it| it.sides.contains_key("src/prices.rs"));
    let split = stage.read(|it| it.laid.len());
    stage.page.update(stage.cx, |it, cx| it.set_layout(Layout::Unified, cx));
    stage.cx.run_until_parked();
    // A line a row: each changed pair is two lines, not one row.
    let (unified, lines) = stage.read(|it| {
        let sides = it.sides["src/prices.rs"].as_ref().unwrap();
        (it.laid.len(), sides.lines.len())
    });
    assert_eq!(unified, lines);
    assert!(unified > split, "{unified} > {split}");
    stage.keys("n");
    let at = stage.read(|it| it.change);
    assert_eq!(at, Some(0));
    // The list's edge dragged far past its most, the sides' to a third.
    stage.page.update(stage.cx, |it, cx| {
        it.laying.drag = Some(crate::layout::Drag::List(px(100.0), 290.0));
        it.dragged_to(px(2_000.0), cx);
        it.end_drag(cx);
        it.laying.diff_width.set(900.0);
        it.laying.drag = Some(crate::layout::Drag::Split(px(450.0), 0.5));
        it.dragged_to(px(300.0), cx);
        it.end_drag(cx);
    });
    let (width, share) = stage.read(|it| (it.laying.list_width(), it.laying.split()));
    assert_eq!(width, LIST_MOST);
    assert!((share - 1.0 / 3.0).abs() < 0.001, "{share}");
    // Another review starts as this one was left.
    let kept = stage.cx.update(|_, cx| Laying::recalled(cx));
    assert_eq!((kept.layout, kept.list_width(), kept.split()), (Layout::Unified, width, share));
    // Twice pressed: as it comes again.
    stage.page.update(stage.cx, |it, cx| it.set_layout(Layout::Split, cx));
    let kept = stage.cx.update(|_, cx| Laying::recalled(cx));
    assert_eq!(kept.layout, Layout::Split);
}

#[gpui::test]
fn question_mark_shows_the_keys_and_any_key_puts_them_away(cx: &mut TestAppContext) {
    let mut stage = open(cx);
    stage.keys("?");
    assert!(stage.read(|it| it.shows_keys));
    // The key that closes it does nothing else.
    let before = stage.selected();
    stage.keys("j");
    assert!(!stage.read(|it| it.shows_keys));
    assert_eq!(stage.selected(), before);
    // Typed in the filter, it is a letter of the filter.
    stage.keys("/");
    stage.cx.simulate_input("?");
    stage.cx.run_until_parked();
    assert!(!stage.read(|it| it.shows_keys));
}

mod agents {
    use std::sync::{Arc, Mutex};

    use futures::StreamExt as _;
    use futures::channel::mpsc::unbounded;
    use overterm_bridge::{Reply, Trial};
    use serde_json::json;

    use super::Home;
    use crate::agents::{Ask, Opening, Rate, agent_feature, is_ref};
    use overterm_git::review::Source;

    #[test]
    fn what_a_call_asks_for_is_checked() {
        assert_eq!(Ask::of(&json!({})), Ok(Ask::Branch));
        assert_eq!(Ask::of(&json!({"kind": "uncommitted"})), Ok(Ask::Uncommitted));
        assert_eq!(
            Ask::of(&json!({"kind": "range", "base": "main"})),
            Ok(Ask::Range { base: "main".into(), head: "HEAD".into() })
        );
        assert_eq!(
            Ask::of(&json!({"kind": "pull_request", "number": 12})),
            Ok(Ask::PullRequest(12))
        );
        for wrong in [
            json!({"kind": "range"}),
            json!({"kind": "range", "base": "--output=x"}),
            json!({"kind": "range", "base": "main..fix"}),
            json!({"kind": "pull_request"}),
            json!({"kind": "pull_request", "number": 0}),
            json!({"kind": "tabs"}),
        ] {
            assert!(Ask::of(&wrong).is_err(), "{wrong}");
        }
        for (name, is) in [("HEAD~2", true), ("v1.2", true), ("a b", false), ("x.lock", false)] {
            assert_eq!(is_ref(name), is, "{name}");
        }
    }

    #[test]
    fn six_a_minute_from_a_pane() {
        let (mut rate, now) = (Rate::default(), std::time::Instant::now());
        assert!((0..6).all(|_| rate.take("one", now)));
        assert!(!rate.take("one", now));
        assert!(rate.take("two", now));
        assert!(rate.take("one", now + Rate::WINDOW));
    }

    /// Offered on a card, and opened only at its Open: in the pane's own checkout.
    #[test]
    fn a_review_is_offered_and_opened_at_a_yes() {
        let home = Home::new();
        let shop = home.shop();
        let asked = Arc::new(Mutex::new(Vec::new()));
        let asks = asked.clone();
        let (opens, mut opened) = unbounded::<Opening>();
        let checkout: crate::agents::Checkout = Arc::new(move |_| Some(shop.clone()));
        let feature = agent_feature(Some(home.loader()), opens, checkout, || true);
        let trial = Trial::new(vec![feature], move |request| {
            asks.lock().unwrap().push(request.question.detail.clone());
            Reply::Yes(String::new())
        })
        .unwrap();
        let wrong = trial.call("ui_open_review", json!({"kind": "range", "base": "nowhere"}));
        assert_eq!(wrong, Err("“nowhere” names no commit in your checkout.".into()));
        let said = trial.call("ui_open_review", json!({"kind": "range", "base": "main"}));
        assert!(said.is_ok_and(|it| it.contains("as a card over your pane")));
        let opening = futures::executor::block_on(opened.next()).unwrap();
        assert_eq!(opening.source, Source::Range { base: "main".into(), head: "HEAD".into() });
        assert_eq!(opening.root, std::fs::canonicalize(home.shop()).unwrap());
        let details = asked.lock().unwrap().clone();
        assert!(
            details.iter().any(|it| it.starts_with("main…HEAD") && it.ends_with("in shop")),
            "{details:?}"
        );
        // The branch against its base.
        let said = trial.call("ui_open_review", json!({}));
        assert!(said.is_ok(), "{said:?}");
        let opening = futures::executor::block_on(opened.next()).unwrap();
        assert!(
            matches!(&opening.source, Source::Branch { base, branch, .. } if base == "main" && branch == "fix")
        );
    }

    #[test]
    fn on_its_base_a_branch_has_nothing_to_compare_with() {
        let home = Home::new();
        home.git(&["checkout", "--quiet", "main"]);
        let shop = home.shop();
        let (opens, _opened) = unbounded::<Opening>();
        let checkout: crate::agents::Checkout = Arc::new(move |_| Some(shop.clone()));
        let feature = agent_feature(Some(home.loader()), opens, checkout, || true);
        let trial = Trial::new(vec![feature], |_| Reply::No).unwrap();
        let said = trial.call("ui_open_review", json!({"kind": "branch"}));
        assert!(said.is_err_and(|it| it.contains("no base to compare with")));
        let nowhere: crate::agents::Checkout = Arc::new(|_| None);
        let (opens, _opened) = unbounded::<Opening>();
        let feature = agent_feature(Some(home.loader()), opens, nowhere, || true);
        let trial = Trial::new(vec![feature], |_| Reply::No).unwrap();
        let said = trial.call("ui_open_review", json!({"kind": "uncommitted"}));
        assert!(said.is_err_and(|it| it.contains("no checkout")));
    }
}
