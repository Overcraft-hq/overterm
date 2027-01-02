//! The panel of earlier conversations, over logs of the test's own.

use std::sync::atomic::AtomicBool;
use std::time::SystemTime;

use overterm_agents::conversations::PAGE;

use super::*;
use crate::reader::Reader;
use crate::sessions::SESSIONS;

pub(super) const CART: &str = "0199a1b2-0000-7000-8000-000000000001";
pub(super) const TAX: &str = "0199a1b2-0000-7000-8000-000000000002";
pub(super) const PAGE_OF: &str = "0199a1b2-0000-7000-8000-000000000003";

impl Home {
    /// One that was written to so many minutes ago.
    fn old(&self, path: &str, minutes: u64) {
        let file = std::fs::File::options().append(true).open(self.0.path().join(path)).unwrap();
        file.set_modified(SystemTime::now() - Duration::from_secs(minutes * 60)).unwrap();
    }

    /// Of three agents, in the repository's two worktrees and elsewhere.
    pub(super) fn earlier(&self) {
        let title = json!({"type": "ai-title", "aiTitle": "A total for the cart"});
        let tool = json!({"type": "tool_use", "id": "1", "name": "Bash",
            "input": {"command": "make test"}});
        let said = answer(json!({"type": "text", "text": "I add the total.\n\nThen I test it."}));
        let lines = [
            title,
            typed("add the total, and test it"),
            said,
            answer(tool),
            answer(json!({"type": "text", "text": "All of the tests pass."})),
        ];
        let folder = "/work/shop-cart/api";
        let lines = lines.map(|mut it| {
            it["cwd"] = json!(folder);
            it
        });
        let cart = format!(".claude/projects/-work-shop-cart-api/{CART}.jsonl");
        self.write(&cart, &lines);
        self.old(&cart, 5);
        let mut other = typed("Which taxes are there?");
        other["cwd"] = json!("/work/shop");
        let tax = format!(".claude/projects/-work-shop/{TAX}.jsonl");
        self.write(&tax, &[other]);
        self.old(&tax, 3 * 60);
        self.codex(PAGE_OF, "/work/shop", "write the page about prices");
        let page =
            format!(".codex/sessions/2026/12/28/rollout-2026-12-28T09-00-00-{PAGE_OF}.jsonl");
        self.old(&page, 26 * 60);
        self.codex("0199a1b2-0000-7000-8000-000000000009", "/work/blog", "elsewhere");
    }
}

impl Stage {
    fn list(&self) -> Entity<crate::sessions::List> {
        self.host.earlier.borrow().as_ref().unwrap().0.clone()
    }

    fn transcript(&self) -> Entity<crate::transcript::Transcript> {
        self.host.earlier.borrow().as_ref().unwrap().1.clone()
    }

    fn sessions(cx: &mut TestAppContext) -> Self {
        let mut stage = Self::new(cx);
        // It is the only panel there, and shown from the start.
        stage.update(|it, window, cx| it.toggle_sidebar(window, cx));
        stage.host.names.reads.set(0);
        stage._home.earlier();
        let first = stage.ids()[0];
        stage.update(|it, window, cx| it.go_to(first, window, cx));
        stage.feed(first, &goes_to("shop"));
        stage
    }

    fn opens_sessions(&mut self) {
        self.update(|it, window, cx| it.show_panel(SESSIONS.id, window, cx));
        self.waits_for("they are read", |it| {
            it.list().read_with(&it.cx, |it, _| it.read.is_some() && !it.is_reading)
        });
    }

    fn waits_for(&mut self, what: &str, mut is_so: impl FnMut(&mut Self) -> bool) {
        let begun = std::time::Instant::now();
        while !is_so(self) {
            assert!(begun.elapsed().as_secs() < 20, "never: {what}");
            std::thread::sleep(Duration::from_millis(2));
            self.cx.run_until_parked();
        }
    }

    fn listed(&self) -> Vec<String> {
        self.list().read_with(&self.cx, |it, _| {
            let all = (0..it.kept.len()).filter_map(|row| it.at(row));
            all.map(|it| it.id.clone()).collect()
        })
    }
}

#[gpui::test]
fn the_newest_first_and_only_the_repositorys(cx: &mut TestAppContext) {
    let mut stage = Stage::sessions(cx);
    stage.pass(30_000);
    assert_eq!(stage.host.names.reads.get(), 0, "nobody looks at it");
    let cart = stage.ids()[1];
    stage.host.names.runs.borrow_mut().insert(CART.into(), cart);
    stage.opens_sessions();
    assert_eq!(stage.listed(), [CART, TAX, PAGE_OF]);
    stage.list().read_with(&stage.cx, |it, _| {
        let places: Vec<String> = (0..3).map(|row| it.place(it.at(row).unwrap())).collect();
        assert_eq!(places, [format!("shop-cart{}api", '/'), "shop".into(), "shop".into()]);
        assert_eq!([it.tab(0), it.tab(1), it.tab(2)], [Some(cart), None, None]);
    });
    // As long as it is on screen, and no longer.
    let before = stage.host.names.reads.get();
    stage.pass(30_000);
    stage.waits_for("it is read again", |it| it.host.names.reads.get() > before);
    stage.update(|it, window, cx| it.show_panel(SESSIONS.id, window, cx));
    stage.cx.run_until_parked();
    let before = stage.host.names.reads.get();
    stage.pass(30_000);
    assert_eq!(stage.host.names.reads.get(), before);
}

#[gpui::test]
fn a_few_words_find_one_and_it_goes_on(cx: &mut TestAppContext) {
    let mut stage = Stage::sessions(cx);
    stage.opens_sessions();
    stage.cx.simulate_keystrokes("/");
    stage.cx.simulate_input("tax");
    stage.cx.run_until_parked();
    assert_eq!(stage.listed(), [TAX]);
    stage.cx.simulate_keystrokes("enter enter");
    let goes = |stage: &Stage| std::mem::take(&mut *stage.host.names.goes.borrow_mut());
    assert_eq!(goes(&stage), [(TAX.to_owned(), false)]);
    stage.cx.simulate_keystrokes("/");
    stage.cx.simulate_input(" gemini");
    stage.cx.run_until_parked();
    assert!(stage.listed().is_empty());
    // Out of the field, all of them are there again.
    stage.cx.simulate_keystrokes("escape");
    assert_eq!(stage.listed().len(), 3);
    stage.cx.simulate_keystrokes("down down shift-enter");
    assert_eq!(goes(&stage), [(TAX.to_owned(), true)]);
    let row = stage.cx.debug_bounds("session 2").expect("a row").center();
    stage.cx.simulate_click(row, Modifiers::none());
    assert_eq!(goes(&stage), [(PAGE_OF.to_owned(), false)]);
}

#[gpui::test]
fn one_is_read_back_at_the_right(cx: &mut TestAppContext) {
    let mut stage = Stage::sessions(cx);
    // More than one page of it.
    let lines: Vec<Value> = (0..900)
        .map(|at| {
            let mut it = typed(&format!("line {at}"));
            it["cwd"] = json!("/work/shop");
            it
        })
        .collect();
    stage._home.write(&format!(".claude/projects/-work-shop/{TAX}.jsonl"), &lines);
    stage.opens_sessions();
    assert_eq!(stage.listed()[0], TAX, "it was written to last");
    stage.cx.simulate_keystrokes("down space");
    let of = |stage: &Stage| {
        stage.transcript().read_with(&stage.cx, |it, _| {
            let ends = it.turns.first().zip(it.turns.last());
            ends.map(|(first, last)| (first.text.clone(), last.text.clone()))
        })
    };
    stage.waits_for("it is read", |it| of(it).is_some());
    assert_eq!(of(&stage).unwrap(), ("line 500".into(), "line 899".into()));
    assert!(stage.cx.debug_bounds("turn 399").is_some(), "its end isn't in sight");
    for first in ["line 100", "line 0"] {
        let earlier = stage.cx.debug_bounds("show earlier").expect("there is more").center();
        stage.cx.simulate_click(earlier, Modifiers::none());
        stage.waits_for("there is more of it", |it| of(it).unwrap().0 == first);
    }
    stage.cx.run_until_parked();
    assert!(stage.cx.debug_bounds("show earlier").is_none());
    assert!(stage.cx.debug_bounds("turn 899").is_some(), "it jumped");
    // Nothing of it is kept once it is closed.
    stage.update(|it, window, cx| it.close_aside(crate::transcript::SESSION.id, window, cx));
    stage.cx.run_until_parked();
    assert_eq!(of(&stage), None);
}

/// In a window with no room for the panel, a terminal and a view, the panel stays beside the
/// conversation it opened: its row says which one is read.
#[gpui::test]
fn the_panel_stays_beside_the_one_it_opened(cx: &mut TestAppContext) {
    let mut stage = Stage::sessions(cx);
    stage.cx.simulate_resize(size(px(900.), px(800.)));
    stage.opens_sessions();
    stage.cx.simulate_keystrokes("down space");
    stage.waits_for("it is read", |it| {
        it.transcript().read_with(&it.cx, |it, _| !it.turns.is_empty())
    });
    let shown = stage.update(|it, _, _| {
        let id = |it: &Rc<dyn Panel>| it.about().id;
        (it.shown_panel().map(id), it.shown_aside().map(id))
    });
    assert_eq!(shown, (Some(SESSIONS.id), Some(crate::transcript::SESSION.id)));
}

#[gpui::test]
fn what_is_off_reads_nothing(cx: &mut TestAppContext) {
    let mut stage = Stage::sessions(cx);
    stage.host.names.is_off.set(true);
    stage.update(|it, window, cx| it.show_panel(SESSIONS.id, window, cx));
    stage.pass(30_000);
    assert_eq!(stage.host.names.reads.get(), 0);
    assert!(stage.list().read_with(&stage.cx, |it, _| it.read.is_none()));
}

/// A database that is there and can't be read isn't one with nothing in it.
#[test]
fn opencodes_that_cant_be_read_are_said_to_be_there() {
    let home = Home(tempfile::tempdir().unwrap());
    home.earlier();
    let folders = ["/work/shop".to_owned(), "/work/shop-cart".to_owned()];
    let goes_on = AtomicBool::new(false);
    let reader = Reader::new(home.0.path().to_owned(), |_| None);
    let listing = reader.list(&folders, PAGE, &goes_on);
    assert_eq!((listing.conversations.len(), listing.is_without_opencode), (3, false));
    home.write(".local/share/opencode/opencode.db", &[json!("no database")]);
    let listing = reader.list(&folders, PAGE, &goes_on);
    assert_eq!((listing.conversations.len(), listing.is_without_opencode), (3, true));
}
