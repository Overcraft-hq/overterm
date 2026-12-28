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
    let shop = home.shop();
    page.update_in(cx, |it, window, cx| {
        window.focus(&it.focus, cx);
        it.look_at(Some(shop), cx);
        it.set_shown(true, cx);
    });
    let mut stage = Stage { page, home, cx };
    stage.until("its files", |it| it.phase == Phase::Loaded && !it.sides.is_empty());
    stage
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
