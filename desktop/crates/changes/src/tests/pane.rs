//! The pane in a window of its own, over a repository of the test's own.

use std::time::{Duration, Instant};

use gpui::{Entity, TestAppContext, VisualTestContext, WeakEntity, px, size};
use overterm_git::status::Kind;
use overterm_window::{ChromeTheme, Tone};

use super::{Home, git_in, numbered};
use crate::card::Action;
use crate::pane::{ChangesPane, FOLDED_ABOVE};
use crate::rows::Row;
use crate::scope::Scope;

struct Stage<'a> {
    pane: Entity<ChangesPane>,
    home: Home,
    cx: &'a mut VisualTestContext,
}

fn open(cx: &mut TestAppContext) -> Stage<'_> {
    // git is a thread's, which a test's clock doesn't know.
    cx.executor().allow_parking();
    let home = Home::new();
    let (reader, platform) = (Some(home.reader()), home.platform.clone());
    let (pane, cx) = cx.add_window_view(|window, cx| {
        let mut pane = ChangesPane::new(reader, platform, WeakEntity::new_invalid(), window, cx);
        let theme = ChromeTheme::of(Tone(0.086, 0.09, 0.102), Tone(0.922, 0.922, 0.941));
        pane.apply(&theme, cx);
        pane
    });
    cx.simulate_resize(size(px(520.0), px(760.0)));
    let shop = home.shop();
    pane.update(cx, |it, cx| it.look_at(Some(shop), cx));
    Stage { pane, home, cx }
}

impl Stage<'_> {
    fn until(&mut self, what: &str, mut is_so: impl FnMut(&ChangesPane) -> bool) {
        let begun = Instant::now();
        loop {
            self.cx.run_until_parked();
            if self.pane.read_with(self.cx, |it, _| is_so(it)) {
                return;
            }
            let failed = self.read(|it| it.failed.clone());
            assert!(begun.elapsed() < Duration::from_secs(30), "in vain: {what} ({failed:?})");
            std::thread::sleep(Duration::from_millis(10));
            self.cx.executor().advance_clock(Duration::from_millis(100));
        }
    }

    fn read<R>(&mut self, read: impl FnOnce(&ChangesPane) -> R) -> R {
        self.pane.read_with(self.cx, |it, _| read(it))
    }

    fn update<R>(
        &mut self,
        update: impl FnOnce(&mut ChangesPane, &mut gpui::Context<ChangesPane>) -> R,
    ) -> R {
        let done = self.pane.update(self.cx, update);
        self.cx.run_until_parked();
        done
    }

    fn show(&mut self) {
        self.update(|it, cx| it.set_shown(true, cx));
        self.until("read", |it| it.read.is_some());
    }

    fn paths(&mut self) -> Vec<String> {
        self.read(|it| it.files().iter().map(|it| it.path.clone()).collect())
    }

    /// Until the files are these, read again after what was done.
    fn until_files(&mut self, paths: &[&str]) {
        self.until(&format!("{paths:?}"), |it| {
            it.files().iter().map(|it| it.path.as_str()).collect::<Vec<_>>() == paths
        });
    }

    fn message(&mut self) -> String {
        self.pane.update(self.cx, |it, cx| it.message.read(cx).text().to_owned())
    }

    fn file(&mut self, path: &str) -> overterm_git::status::ChangedFile {
        self.read(|it| it.files().iter().find(|it| it.path == path).cloned()).unwrap()
    }
}

#[gpui::test]
fn it_reads_only_while_it_is_on_screen(cx: &mut TestAppContext) {
    let mut stage = open(cx);
    stage.home.write("shop/notes.txt", "a\n");
    std::thread::sleep(Duration::from_millis(300));
    stage.cx.run_until_parked();
    assert_eq!(stage.read(|it| (it.reads, it.read.is_none())), (0, true));
    stage.show();
    assert_eq!(stage.paths(), ["notes.txt"]);
    // What is written in the checkout is read again by itself.
    stage.home.write("shop/more.txt", "b\n");
    stage.until_files(&["more.txt", "notes.txt"]);
    // Put away: nothing more is read, and what stood stays.
    stage.update(|it, cx| it.set_shown(false, cx));
    let reads = stage.read(|it| it.reads);
    stage.home.write("shop/third.txt", "c\n");
    for _ in 0..30 {
        std::thread::sleep(Duration::from_millis(100));
        stage.cx.executor().advance_clock(Duration::from_millis(500));
        stage.cx.run_until_parked();
    }
    assert_eq!(stage.read(|it| it.reads), reads);
    assert_eq!(stage.paths(), ["more.txt", "notes.txt"]);
}

#[gpui::test]
fn a_file_is_staged_taken_back_and_discarded(cx: &mut TestAppContext) {
    let mut stage = open(cx);
    stage.home.write("shop/src/prices.rs", &numbered(1..=21));
    stage.home.write("shop/new.txt", "new\n");
    stage.show();
    let prices = stage.file("src/prices.rs");
    stage.update(|it, cx| it.toggle_staged(&prices, cx));
    stage.until("staged", |it| it.files().iter().any(|it| it.path == "src/prices.rs" && it.staged));
    let prices = stage.file("src/prices.rs");
    stage.update(|it, cx| it.toggle_staged(&prices, cx));
    stage.until("unstaged", |it| it.files().iter().all(|it| !it.staged));
    stage.update(|it, cx| it.stage_all(cx));
    stage.until("all staged", |it| it.files().iter().all(|it| it.staged));
    stage.update(|it, cx| it.unstage_all(cx));
    stage.until("none staged", |it| it.files().iter().all(|it| !it.staged));
    // Back to HEAD; one HEAD doesn't have goes to the Trash, never away.
    let prices = stage.file("src/prices.rs");
    stage.update(|it, cx| it.discard_now(prices, cx));
    stage.until_files(&["new.txt"]);
    assert_eq!(stage.home.read("shop/src/prices.rs"), numbered(1..=20));
    let new = stage.file("new.txt");
    stage.update(|it, cx| it.discard_now(new, cx));
    stage.until_files(&[]);
    assert!(!stage.home.shop().join("new.txt").exists());
    assert_eq!(
        stage.read(|it| it.empty()).as_deref(),
        Some("Nothing to commit: the checkout is as HEAD has it.")
    );
}

#[gpui::test]
fn a_hunk_and_picked_lines_are_staged_from_the_card(cx: &mut TestAppContext) {
    let mut stage = open(cx);
    let text = numbered(1..=20)
        .replace("line 2\n", "LINE 2\n")
        .replace("line 15\n", "LINE 15\nline 15.5\n");
    stage.home.write("shop/src/prices.rs", &text);
    stage.show();
    // Few files: the cards are open, their lines in the list.
    stage.until("its card", |it| it.rows.iter().any(|row| matches!(row, Row::Line(..))));
    let id = stage.read(|it| {
        let card = it.open["src/prices.rs"].card.as_ref().unwrap();
        card.lines.iter().find(|it| it.text == "line 15.5").unwrap().id
    });
    let last = stage
        .read(|it| *it.open["src/prices.rs"].card.as_ref().unwrap().hunks.keys().last().unwrap());
    stage.update(|it, cx| it.pick("src/prices.rs", id, false, cx));
    assert_eq!(stage.read(|it| it.picked_text()).as_deref(), Some("line 15.5"));
    stage.cx.update(|window, cx| {
        stage.pane.update(cx, |it, cx| it.act("src/prices.rs", last, Action::Stage, window, cx));
    });
    stage.until("the line staged", |it| it.files().iter().any(|it| it.staged));
    let staged = stage.home.git(&["diff", "--cached"]);
    assert!(staged.contains("+line 15.5") && !staged.contains("LINE"), "{staged}");
    assert!(stage.read(|it| it.picks.is_empty()));
    // The first hunk whole, once the card is read again.
    stage.until("read again", |it| {
        let card = it.open.get("src/prices.rs").and_then(|it| it.card.as_ref());
        card.is_some_and(|it| it.unstaged_from.is_some())
    });
    let first = stage.read(|it| {
        let card = it.open["src/prices.rs"].card.as_ref().unwrap();
        card.hunks.iter().find(|(_, hunk)| hunk.patch.contains("+LINE 2")).map(|(id, _)| *id)
    });
    stage.cx.update(|window, cx| {
        stage.pane.update(cx, |it, cx| {
            it.act("src/prices.rs", first.unwrap(), Action::Stage, window, cx)
        });
    });
    let (shop, platform) = (stage.home.shop(), stage.home.platform.clone());
    stage.until("both staged", |_| {
        git_in(&shop, &platform, &["diff", "--cached"]).contains("+LINE 2")
    });
}

#[gpui::test]
fn a_commit_takes_everything_when_nothing_is_staged(cx: &mut TestAppContext) {
    let mut stage = open(cx);
    stage.home.write("shop/src/prices.rs", &numbered(1..=21));
    stage.home.write("shop/new.txt", "new\n");
    stage.show();
    stage.cx.update(|window, cx| stage.pane.update(cx, |it, cx| it.compose(window, cx)));
    stage.update(|it, cx| it.message.update(cx, |it, cx| it.set_text("Eleven prices", cx)));
    stage.cx.update(|window, cx| stage.pane.update(cx, |it, cx| it.commit(window, cx)));
    stage.until_files(&[]);
    assert_eq!(stage.home.git(&["log", "-1", "--format=%s"]).trim(), "Eleven prices");
    assert_eq!(stage.read(|it| (it.composing, it.failed.clone())), (false, None));
    assert_eq!(stage.message(), "");
    // Amend begins from the last message.
    stage.update(|it, cx| it.set_amend(true, cx));
    let begun = Instant::now();
    while stage.message().is_empty() && begun.elapsed() < Duration::from_secs(20) {
        std::thread::sleep(Duration::from_millis(10));
        stage.cx.run_until_parked();
    }
    assert_eq!(stage.message(), "Eleven prices");
}

#[gpui::test]
fn many_files_start_folded_and_branch_compares_with_main(cx: &mut TestAppContext) {
    let mut stage = open(cx);
    stage.home.git(&["checkout", "--quiet", "-b", "fix/prices"]);
    stage.home.write("shop/src/prices.rs", &numbered(1..=21));
    stage.home.git(&["commit", "--quiet", "--all", "--message=eleven"]);
    for at in 0..=FOLDED_ABOVE {
        stage.home.write(&format!("shop/many/{at}.txt"), "x\n");
    }
    stage.show();
    assert_eq!(stage.paths().len(), FOLDED_ABOVE + 1);
    assert!(
        stage
            .read(|it| it.every_card_folded()
                && it.rows.iter().all(|row| matches!(row, Row::File(_))))
    );
    stage.update(|it, cx| it.toggle_fold("many/0.txt", cx));
    stage.until("its lines", |it| it.rows.iter().any(|row| matches!(row, Row::Line(0, _))));
    stage.update(|it, cx| it.choose(Scope::Branch, cx));
    assert_eq!(stage.read(|it| it.scope_note()).as_deref(), Some("Since main · 1 commit"));
    stage.until("the branch's files", |it| it.files().len() == FOLDED_ABOVE + 2);
    assert_eq!(stage.file("src/prices.rs").kind, Kind::Modified);
}

/// A whole file rewritten: every line is a row, and only those in sight are drawn.
#[gpui::test]
fn ten_thousand_lines_are_rows_of_their_own(cx: &mut TestAppContext) {
    let mut stage = open(cx);
    stage.home.write("shop/src/prices.rs", &numbered(1..=10_000).replace("line", "LINE"));
    stage.show();
    stage.until("its lines", |it| it.rows.len() > 10_000);
    let begun = Instant::now();
    let mut slowest = Duration::ZERO;
    for step in 0..50 {
        let one = Instant::now();
        stage.update(|it, cx| {
            it.scroll.scroll_to_item(step * 200, gpui::ScrollStrategy::Top);
            cx.notify();
        });
        stage.cx.update(|window, _| window.refresh());
        stage.cx.run_until_parked();
        slowest = slowest.max(one.elapsed());
    }
    println!("50 steps through 10,000 rows: {:?}, the slowest {slowest:?}", begun.elapsed());
    // Unoptimised and on a shared machine: only what would be a list of all of them fails.
    assert!(slowest < Duration::from_secs(1), "{slowest:?}");
}

/// The files' marks come from a status of their own while the pane isn't on
/// screen, and from the pane's own reading while it shows that checkout.
#[gpui::test]
fn the_files_marks_and_the_count(cx: &mut TestAppContext) {
    let mut stage = open(cx);
    stage.home.write("shop/.gitignore", "target/\n");
    stage.home.write("shop/target/debug/shop", "x");
    stage.home.write("shop/src/prices.rs", &numbered(1..=21));
    let shop = stage.home.shop();
    stage.update(|it, cx| it.files_look(Some(shop.clone()), cx));
    stage.until("the marks", |it| it.given.is_some());
    let marks = stage.read(|it| it.given.clone().unwrap());
    assert!(marks[&shop.join("target")].is_faint);
    assert_eq!(marks[&shop.join("src/prices.rs")].says, "modified");
    assert_eq!(marks[&shop.join("src")].says, "has changes");
    assert_eq!(marks[&shop.join(".gitignore")].says, "untracked");
    assert_eq!(
        stage.read(|it| it.badge),
        Some(crate::scope::Badge::Uncommitted { added: 2, removed: 0 })
    );
    // Shown, the pane reads that checkout and the marks with it: no status of their own.
    stage.show();
    assert!(stage.read(|it| it.marking_root().is_none()));
    stage.update(|it, _| it.given = None);
    stage.home.write("shop/more.txt", "y\n");
    stage.until("the marks again", |it| {
        it.given.as_ref().is_some_and(|it| it.contains_key(&shop.join("more.txt")))
    });
    assert!(stage.read(|it| it.given.as_ref().unwrap()[&shop.join("target")].is_faint));
    // Neither on screen: nothing is read, and nothing is counted.
    stage.update(|it, cx| it.set_shown(false, cx));
    stage.update(|it, cx| it.files_look(None, cx));
    assert_eq!(stage.read(|it| (it.badge, it.marking_root().is_none())), (None, true));
}

/// A merge stopped on a conflict: said with its files; resolved by hand,
/// marked resolved, then continued.
#[gpui::test]
fn a_merge_that_stopped_is_resolved_and_continued(cx: &mut TestAppContext) {
    let mut stage = open(cx);
    stage.home.git(&["checkout", "--quiet", "-b", "idea"]);
    stage.home.write("shop/README.md", "# Idea\n");
    stage.home.git(&["commit", "--quiet", "--all", "--message=idea"]);
    stage.home.git(&["checkout", "--quiet", "main"]);
    stage.home.write("shop/README.md", "# Main\n");
    stage.home.git(&["commit", "--quiet", "--all", "--message=main"]);
    // git's 1: it stopped.
    let stopped = std::process::Command::new("git")
        .args(["merge", "idea"])
        .current_dir(stage.home.shop())
        .env("GIT_CONFIG_GLOBAL", stage.home.path("no-config"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("HOME", stage.home.path(""))
        .output()
        .unwrap();
    assert!(!stopped.status.success());
    stage.show();
    stage.until("the conflict", |it| {
        it.read.as_ref().and_then(|r| r.as_ref().ok()).is_some_and(|r| r.conflicts.is_some())
    });
    let (operation, unresolved, markers) = stage.read(|it| {
        let read = it.read.as_ref().unwrap().as_ref().unwrap();
        let progress = read.conflicts.as_ref().unwrap();
        let markers = progress.markers.get("README.md").map(|it| it.conflicts);
        (progress.operation, progress.unresolved.len(), markers)
    });
    assert_eq!(operation, Some(overterm_git::state::InProgress::Merge));
    assert_eq!((unresolved, markers), (1, Some(1)));
    let brief = stage.read(|it| it.conflicts_brief()).unwrap();
    assert!(brief.contains("- README.md (both changed · 1 conflict)"), "{brief}");
    // Continue is refused while a file is in conflict.
    stage.update(|it, cx| it.continue_operation(cx));
    assert_eq!(stage.read(|it| it.failed.clone()).as_deref(), Some("Resolve every file first."));
    // Resolved by hand: no markers left, so marked resolved without asking.
    stage.home.write("shop/README.md", "# Both\n");
    stage.until("no markers", |it| {
        let read = it.read.as_ref().and_then(|r| r.as_ref().ok());
        let progress = read.and_then(|r| r.conflicts.as_ref());
        progress.and_then(|p| p.markers.get("README.md")).is_some_and(|m| m.conflicts == 0)
    });
    stage.pane.update_in(stage.cx, |it, window, cx| it.mark_resolved("README.md", window, cx));
    stage.until("resolved", |it| {
        let read = it.read.as_ref().and_then(|r| r.as_ref().ok());
        read.and_then(|r| r.conflicts.as_ref()).is_some_and(|p| p.unresolved.is_empty())
    });
    stage.update(|it, cx| it.continue_operation(cx));
    stage.until("merged", |it| {
        it.read.as_ref().and_then(|r| r.as_ref().ok()).is_some_and(|r| r.conflicts.is_none())
    });
    let parents = stage.home.git(&["log", "-1", "--format=%P"]);
    assert_eq!(parents.split_whitespace().count(), 2, "a merge commit");
}

/// Push: a branch not pushed yet goes to the one remote and gets its
/// upstream; a commit more is said, and pushed.
#[gpui::test]
fn push_says_what_the_upstream_lacks(cx: &mut TestAppContext) {
    let mut stage = open(cx);
    git_in(&stage.home.path("remote.git"), &stage.home.platform, &["init", "--quiet", "--bare"]);
    let remote = stage.home.path("remote.git");
    stage.home.git(&["remote", "add", "origin", remote.to_str().unwrap()]);
    stage.show();
    assert_eq!(stage.read(|it| it.push_words()).as_deref(), Some("Not pushed yet"));
    stage.pane.update_in(stage.cx, |it, window, cx| it.push(window, cx));
    stage.until("pushed", |it| !it.pushing && it.push_words().is_none());
    stage.home.write("shop/more.txt", "more\n");
    stage.home.git(&["add", "--all"]);
    stage.home.git(&["commit", "--quiet", "--message=more"]);
    stage.until("ahead", |it| it.push_words().as_deref() == Some("↑1 to origin/main"));
    stage.pane.update_in(stage.cx, |it, window, cx| it.push(window, cx));
    stage.until("pushed again", |it| !it.pushing && it.push_words().is_none());
    let pushed = git_in(&remote, &stage.home.platform, &["rev-parse", "main"]);
    assert_eq!(pushed, stage.home.git(&["rev-parse", "HEAD"]));
}
