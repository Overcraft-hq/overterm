//! Why the files changed: the agents' logs (made up, in the test's own home), By Reason,
//! Commit Alone and Draft.

use std::time::{Duration, Instant};

use gpui::{Entity, TestAppContext, VisualTestContext, WeakEntity, px, size};
use jiff::Timestamp;

use super::Home;
use crate::pane::ChangesPane;
use crate::rows::Row;
use crate::why::{self, Agents, ByReason, Why};

#[test]
fn the_logs_are_read_from_where_the_branch_left_its_base() {
    let now = Timestamp::from_second(2_000_000_000).unwrap();
    let week = now.checked_sub(why::WINDOW).unwrap();
    assert_eq!(why::since(None, now), week);
    assert_eq!(why::since(Some(""), now), week);
    // The oldest of both times: a rebase keeps when the work was written.
    let said = "1700000300 1700000900\n1700000100 1700000950\n";
    assert_eq!(why::since(Some(said), now), Timestamp::from_second(1_700_000_100).unwrap());
}

struct Stage<'a> {
    pane: Entity<ChangesPane>,
    home: Home,
    cx: &'a mut VisualTestContext,
}

fn open(cx: &mut TestAppContext, home: Home) -> Stage<'_> {
    cx.executor().allow_parking();
    let (reader, platform) = (Some(home.reader()), home.platform.clone());
    let agents = Agents::of(&platform);
    let (pane, cx) = cx.add_window_view(|window, cx| {
        let mut pane = ChangesPane::new(reader, platform, WeakEntity::new_invalid(), window, cx);
        pane.agents = Some(agents);
        pane
    });
    cx.simulate_resize(size(px(520.0), px(760.0)));
    let shop = home.shop();
    pane.update(cx, |it, cx| {
        it.look_at(Some(shop), cx);
        it.set_shown(true, cx);
    });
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
            let failed = self.pane.read_with(self.cx, |it, _| it.failed.clone());
            assert!(begun.elapsed() < Duration::from_secs(30), "in vain: {what} ({failed:?})");
            std::thread::sleep(Duration::from_millis(10));
            self.cx.executor().advance_clock(Duration::from_millis(100));
        }
    }

    fn update<R>(
        &mut self,
        update: impl FnOnce(&mut ChangesPane, &mut gpui::Context<ChangesPane>) -> R,
    ) -> R {
        let done = self.pane.update(self.cx, update);
        self.cx.run_until_parked();
        done
    }

    fn message(&mut self) -> String {
        self.pane.update(self.cx, |it, cx| it.message.read(cx).text().to_owned())
    }
}

/// Two files an agent wrote, for two reasons, and one nobody explains.
fn home() -> Home {
    let home = Home::new();
    home.write("shop/notes.txt", "notes\n");
    home.write("shop/tax.txt", "tax\n");
    home.write("shop/mine.txt", "mine\n");
    home.transcript(
        "shop",
        "0199a1b2-0000-7000-8000-000000000001",
        &[("Add the release notes.", "notes.txt", true), ("Compute the tax.", "tax.txt", true)],
    );
    home
}

#[gpui::test]
fn each_file_says_why_an_agent_changed_it(cx: &mut TestAppContext) {
    let mut stage = open(cx, home());
    stage.until("the reasons", |it| it.why.files.len() == 2);
    let said =
        |it: &ChangesPane, path: &str| it.why.of(path).first().map(|it| it.reason.text.clone());
    let (notes, mine) =
        stage.pane.read_with(stage.cx, |it, _| (said(it, "notes.txt"), said(it, "mine.txt")));
    assert_eq!(notes.as_deref(), Some("Add the release notes."));
    assert_eq!(mine, None);
    // A row under its head, one only for a file with a reason.
    let whys = stage.pane.read_with(stage.cx, |it, _| {
        it.rows.iter().filter(|row| matches!(row, Row::Why(..))).count()
    });
    assert_eq!(whys, 2);
}

#[gpui::test]
fn by_reason_stages_one_reason_and_commit_alone_fills_the_message(cx: &mut TestAppContext) {
    let mut stage = open(cx, home());
    stage.until("the reasons", |it| it.why.files.len() == 2);
    stage.update(|it, cx| it.set_by_reason(true, cx));
    stage.until("the groups", |it| it.groups().is_some_and(|it| it.len() == 3));
    let words: Vec<Option<String>> = stage.pane.read_with(stage.cx, |it, _| {
        it.groups().unwrap().iter().map(|it| it.reason.as_ref().map(|it| it.text.clone())).collect()
    });
    assert!(words.contains(&Some("Compute the tax.".into())), "{words:?}");
    assert_eq!(words.last(), Some(&None), "what no edit covers goes last");
    // mine.txt staged by hand first: Commit Alone puts it back.
    stage.home.git(&["add", "mine.txt"]);
    stage.update(|it, cx| it.reads(cx));
    stage.until("mine staged", |it| it.files().iter().any(|it| it.path == "mine.txt" && it.staged));
    let id = stage.pane.read_with(stage.cx, |it, _| {
        let groups = it.groups().unwrap();
        groups
            .iter()
            .find(|it| it.reason.as_ref().is_some_and(|it| it.text == "Compute the tax."))
            .unwrap()
            .id()
    });
    stage.cx.update(|window, cx| stage.pane.update(cx, |it, cx| it.commit_alone(&id, window, cx)));
    stage.until("tax alone staged", |it| {
        let staged: Vec<&str> =
            it.files().iter().filter(|it| it.staged).map(|it| it.path.as_str()).collect();
        staged == ["tax.txt"]
    });
    assert!(stage.pane.read_with(stage.cx, |it, _| it.composing));
    assert_eq!(stage.message(), "Compute the tax");
    // What the person writes stays theirs.
    stage.update(|it, cx| it.message.update(cx, |it, cx| it.set_text("Mine", cx)));
    assert!(!stage.pane.read_with(stage.cx, |it, cx| it.can_draft(cx)));
}

#[gpui::test]
fn draft_writes_the_message_from_the_reasons(cx: &mut TestAppContext) {
    let home = home();
    std::fs::remove_file(home.path("shop/mine.txt")).unwrap();
    let mut stage = open(cx, home);
    stage.until("the reasons", |it| it.why.files.len() == 2);
    stage.cx.update(|window, cx| stage.pane.update(cx, |it, cx| it.compose(window, cx)));
    assert!(stage.pane.read_with(stage.cx, |it, cx| it.can_draft(cx)));
    stage.update(|it, cx| it.draft(cx));
    stage.until("the draft", |it| it.prefilled.is_some());
    let message = stage.message();
    assert!(
        message.starts_with("Add the release notes") || message.starts_with("Compute the tax"),
        "{message}"
    );
    assert!(message.contains("\n\n- "), "the other reason below it: {message}");
}

#[test]
fn an_untracked_file_goes_whole_to_its_newest_reason() {
    let mut why = Why::default();
    let edit = |text: &str, second: i64| overterm_usage::edits::Edit {
        agent: overterm_usage::spending::Agent::Claude,
        session: "s".into(),
        at: Timestamp::from_second(second).ok(),
        hunks: Vec::new(),
        is_new: true,
        reason: std::sync::Arc::new(overterm_usage::edits::Reason {
            text: text.into(),
            source: overterm_usage::edits::Source::Said,
        }),
    };
    why.files.insert("a.txt".into(), vec![edit("Newer.", 20), edit("Older.", 10)]);
    let grouped = ByReason::new("", &[], &["a.txt".into(), "b.txt".into()], &why);
    let words: Vec<_> =
        grouped.groups.iter().map(|it| it.reason.as_ref().map(|it| it.text.as_str())).collect();
    assert_eq!(words, [Some("Newer."), None]);
    assert_eq!(why.of("a.txt").len(), 2);
    let (patch, untracked) = overterm_git::reasons::patch(&grouped.groups[0], &grouped.files);
    assert_eq!((patch.as_str(), untracked), ("", vec!["a.txt".to_owned()]));
}

#[gpui::test]
fn question_mark_shows_the_keys_and_any_key_puts_them_away(cx: &mut TestAppContext) {
    let mut stage = open(cx, home());
    stage.until("read", |it| it.read.is_some());
    let focus = stage.pane.read_with(stage.cx, |it, _| it.focus.clone());
    stage.cx.update(|window, cx| window.focus(&focus, cx));
    stage.cx.simulate_keystrokes("?");
    stage.cx.run_until_parked();
    assert!(stage.pane.read_with(stage.cx, |it, _| it.shows_keys));
    let marked = stage.pane.read_with(stage.cx, |it, _| it.marked.clone());
    stage.cx.simulate_keystrokes("j");
    stage.cx.run_until_parked();
    let (shows, now) = stage.pane.read_with(stage.cx, |it, _| (it.shows_keys, it.marked.clone()));
    assert!(!shows);
    assert_eq!(now, marked, "the key that closed it did nothing else");
}
