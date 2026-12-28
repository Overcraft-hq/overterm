//! The board and the comparison in a window whose terminals have no programs, over tasks
//! that are only told of.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use ghostty_config::Action;
use gpui::{
    App, Context, Entity, Modifiers, MouseButton, Task, TestAppContext, VisualTestContext, Window,
    WindowHandle, px, size,
};
use jiff::Timestamp;
use overterm_activity::agent::Agent;
use overterm_layout::{Opening, TabId};
use overterm_tasks::board::Worktree;
use overterm_tasks::compare::{Changed, Cost};
use overterm_tasks::{Archived, Task as Begun};
use overterm_terminal::{TerminalPane, TerminalSettings};
use overterm_window::{Host, Item, Panel, Runs, Takes, Workspace};

use crate::board::List;
use crate::comparison::Siblings;
use crate::known::{Does, Known, Measured, Read, Source, show_comparison};
use crate::{BOARD, Board, COMPARISON, Comparison};

/// What is told, and what was asked for.
#[derive(Default)]
pub struct Told {
    pub read: RefCell<Read>,
    pub reads: RefCell<usize>,
    pub measured: RefCell<HashMap<PathBuf, Measured>>,
    /// For each measuring whether the costs were wanted.
    pub costs: RefCell<Vec<bool>>,
    pub asked: RefCell<Vec<Does>>,
}

struct Teller(Rc<Told>);

impl Source for Teller {
    fn read(&self, _: Option<PathBuf>, _: Vec<PathBuf>, _: &mut App) -> Task<Read> {
        *self.0.reads.borrow_mut() += 1;
        Task::ready(self.0.read.borrow().clone())
    }

    fn measure(&self, _: Vec<Begun>, costs: bool, _: &mut App) -> Task<HashMap<PathBuf, Measured>> {
        self.0.costs.borrow_mut().push(costs);
        let of = |it: &Measured| Measured { cost: it.cost.filter(|_| costs), ..*it };
        let all = self.0.measured.borrow();
        Task::ready(all.iter().map(|(path, it)| (path.clone(), of(it))).collect())
    }

    fn does(&self, what: Does, _: &mut Workspace, _: &mut Window, _: &mut Context<Workspace>) {
        self.0.asked.borrow_mut().push(what);
    }
}

type Views = (Entity<List>, Entity<Siblings>);

pub struct Scripted {
    pub settings: TerminalSettings,
    pub told: Rc<Told>,
    pub views: RefCell<Option<Views>>,
}

impl Host for Scripted {
    fn open_with(&self, _: Takes, _: &Workspace, _: &mut App) {}

    fn terminal(
        &self,
        _: Option<PathBuf>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Entity<TerminalPane>, String> {
        TerminalPane::scripted(self.settings.clone(), window, cx).map_err(|it| it.to_string())
    }

    fn runs(&self, _: &Entity<TerminalPane>, _: &App) -> Runs {
        Box::new(|| false)
    }

    fn file(&self, _: &Path, _: &mut Window, _: &mut Context<Workspace>) -> Rc<dyn Item> {
        unreachable!("no file is opened here")
    }

    fn panels(&self, _: &mut Window, cx: &mut Context<Workspace>) -> Vec<Rc<dyn Panel>> {
        let known = Known::new(Rc::new(Teller(self.told.clone())), cx);
        let (board, siblings) = (Board::new(known.clone(), cx), Comparison::new(known, cx));
        self.views.replace(Some((board.0.clone(), siblings.0.clone())));
        vec![Rc::new(board), Rc::new(siblings)]
    }

    fn perform(&self, _: &Action, _: &Workspace, _: &mut App) {}
}

pub fn at(minutes: i64) -> Timestamp {
    Timestamp::from_second(1_700_000_000 + minutes * 60).unwrap()
}

pub fn task(name: &str, text: &str, agent: Option<Agent>, minutes: i64) -> Begun {
    let branch = format!("feat/{name}");
    let mut it = Begun::new(format!("/work/shop-{name}"), "/work/shop", branch, at(minutes));
    (it.text, it.agent, it.base) = (text.into(), agent, "main".into());
    it
}

/// Two that were begun together, one by itself, one put away, and a worktree of no task.
pub fn told() -> Rc<Told> {
    let mut claude = task("cart-claude", "Give the cart a total", Some(Agent::Claude), 0);
    let mut codex = task("cart-codex", "Give the cart a total", Some(Agent::Codex), 1);
    (claude.comparison, codex.comparison) = (Some("one".into()), Some("one".into()));
    let mut old = task("old", "Drop the old API", Some(Agent::Claude), 2);
    old.archived = Some(Archived { at: at(9), head: None, is_committed: true });
    let tasks = vec![claude, codex, task("tax", "Tax by country", None, 3), old];
    let hand = Worktree {
        path: "/work/shop-hand".into(),
        branch: Some("fix/hand".into()),
        pull_request: None,
    };
    let read = Read { tasks, worktrees: vec![hand], ..Read::default() };
    let measured = |added, dollars| Measured {
        changed: Some(Changed { files: 2, added, removed: 3 }),
        cost: Some(Cost::Read { dollars: Some(dollars), tokens: 340_000, last: None }),
        uncommitted: Some(1),
    };
    let measured = [("cart-claude", measured(40, 1.2)), ("cart-codex", measured(7, 0.4))];
    let measured = measured.map(|(name, it)| (PathBuf::from(format!("/work/shop-{name}")), it));
    Rc::new(Told {
        read: RefCell::new(read),
        measured: RefCell::new(measured.into()),
        ..Told::default()
    })
}

struct Stage {
    cx: VisualTestContext,
    window: WindowHandle<Workspace>,
    host: Rc<Scripted>,
}

impl Stage {
    fn new(cx: &mut TestAppContext, tabs: &[&str]) -> Self {
        let host = Rc::new(Scripted {
            settings: TerminalSettings::default(),
            told: told(),
            views: RefCell::default(),
        });
        let made = host.clone();
        let window = cx.open_window(size(px(1_300.), px(700.)), |window, cx| {
            Workspace::new(made, TerminalSettings::default(), true, window, cx)
        });
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.update(|window, cx| {
            let keys = ghostty_config::Keybinds::default();
            overterm_window::bind_keys(&keys, &[&BOARD, &COMPARISON], cx);
            window.activate_window();
        });
        let mut stage = Self { cx, window, host };
        for folder in tabs {
            let folder = Some(PathBuf::from(folder));
            stage
                .update(|it, window, cx| it.open_terminal(folder, Opening::Here, None, window, cx));
        }
        stage.cx.run_until_parked();
        stage
    }

    fn update<R>(
        &mut self,
        update: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) -> R,
    ) -> R {
        let done = self.window.update(&mut self.cx, update).unwrap();
        self.cx.run_until_parked();
        done
    }

    fn told(&self) -> Rc<Told> {
        self.host.told.clone()
    }

    fn asked(&self) -> Vec<Does> {
        self.told().asked.take()
    }

    fn show(&mut self, id: &'static str) {
        self.update(|it, window, cx| it.show_panel(id, window, cx));
        self.pass(100);
    }

    fn pass(&mut self, milliseconds: u64) {
        self.cx.executor().advance_clock(Duration::from_millis(milliseconds));
        self.cx.run_until_parked();
    }

    fn front(&mut self) -> Option<TabId> {
        self.update(|it, _, _| it.tabs().selected_id())
    }

    #[track_caller]
    fn press(&mut self, name: &'static str) {
        let bounds = self.cx.debug_bounds(name).unwrap_or_else(|| panic!("no {name}"));
        self.cx.simulate_click(bounds.center(), Modifiers::none());
        self.cx.run_until_parked();
    }

    fn shows(&mut self, name: &'static str) -> bool {
        self.cx.update(|window, _| window.refresh());
        self.cx.run_until_parked();
        self.cx.debug_bounds(name).is_some()
    }
}

/// Nothing is read until somebody looks, and nothing after that.
#[gpui::test]
fn the_board_reads_only_while_it_is_shown(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, &["/work/shop"]);
    stage.pass(20_000);
    assert_eq!(*stage.told().reads.borrow(), 0);
    stage.show(BOARD.id);
    assert!(*stage.told().reads.borrow() >= 1);
    for name in ["column Open", "column No Tab", "column Archived", "task feat/tax"] {
        let is_there = name != "column Open";
        assert_eq!(stage.shows(name), is_there, "{name}");
    }
    assert!(stage.shows("task fix/hand"), "a worktree of no task is one too");
    let before = *stage.told().reads.borrow();
    stage.pass(5_000);
    assert!(*stage.told().reads.borrow() > before);
    stage.show(BOARD.id);
    let before = *stage.told().reads.borrow();
    stage.pass(20_000);
    assert_eq!(*stage.told().reads.borrow(), before, "it isn't shown any more");
}

#[gpui::test]
fn a_row_goes_to_its_tab_or_opens_one(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, &["/work/shop-tax", "/work/shop"]);
    let tabs: Vec<TabId> = stage.update(|it, _, _| it.tabs().iter().map(|it| it.id).collect());
    assert_eq!(stage.front(), Some(tabs[1]));
    stage.show(BOARD.id);
    assert!(stage.shows("column Open"));
    stage.press("task feat/tax");
    assert_eq!((stage.front(), stage.asked()), (Some(tabs[0]), Vec::new()));
    stage.show(BOARD.id);
    if !stage.shows("the board") {
        stage.show(BOARD.id);
    }
    // Its button is no second press on the row.
    stage.press("Open Again feat/cart-codex");
    assert_eq!(stage.asked(), [Does::Open("/work/shop-cart-codex".into())]);
    stage.press("Restore feat/old");
    assert!(matches!(&stage.asked()[..], [Does::Restore(it)] if it.branch == "feat/old"));
}

#[gpui::test]
fn what_a_rows_menu_offers(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, &["/work/shop"]);
    stage.show(BOARD.id);
    let mut offers = |name: &'static str| {
        let at = stage.cx.debug_bounds(name).unwrap().center();
        stage.cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
        stage.cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::none());
        stage.cx.run_until_parked();
        let labels = stage.window.read_with(&stage.cx, |it, cx| it.menu_labels(cx)).unwrap();
        stage.cx.simulate_keystrokes("escape");
        stage.cx.run_until_parked();
        labels.unwrap_or_default()
    };
    let (archive, remove, forget) = ("Archive Task…", "Remove Worktree…", "Forget Task");
    assert_eq!(
        offers("task feat/cart-claude"),
        ["Open Again", "Compare Agents", "-", archive, remove, "-", forget]
    );
    // One that no task is of can only be removed; one put away has nothing to remove.
    assert_eq!(offers("task fix/hand"), ["Open", "-", remove]);
    assert_eq!(offers("task feat/old"), ["Restore", "-", forget]);
}

#[gpui::test]
fn the_board_by_its_keys(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, &["/work/shop"]);
    stage.show(BOARD.id);
    let list = stage.host.views.borrow().clone().unwrap().0;
    let first = stage.cx.read(|cx| list.read(cx).highlighted.clone());
    stage.cx.simulate_keystrokes("down");
    let second = stage.cx.read(|cx| list.read(cx).highlighted.clone());
    assert_ne!(first, second);
    stage.cx.simulate_keystrokes("up up enter");
    stage.cx.run_until_parked();
    assert_eq!(stage.asked(), [Does::Open(first.unwrap().0)]);
}

/// A checkout on a disk that isn't there is said to be so.
#[gpui::test]
fn one_that_cannot_be_reached_says_so(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, &["/work/shop"]);
    stage.told().read.borrow_mut().away.insert("/work/shop-tax".into());
    stage.show(BOARD.id);
    let there = |stage: &mut Stage, name| stage.cx.debug_bounds(name).unwrap().size.height;
    assert!(there(&mut stage, "task feat/tax") > there(&mut stage, "task fix/hand"));
}

#[gpui::test]
fn agents_are_compared_and_one_is_kept(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, &["/work/shop", "/work/shop-cart-claude"]);
    stage.update(|it, window, cx| show_comparison("one".into(), it, window, cx));
    stage.pass(100);
    assert!(stage.shows("sibling feat/cart-claude") && stage.shows("sibling feat/cart-codex"));
    assert!(!stage.shows("sibling feat/tax"));
    let siblings = stage.host.views.borrow().clone().unwrap().1;
    let cost = |stage: &mut Stage| {
        let of = Path::new("/work/shop-cart-codex");
        stage.cx.read(|cx| siblings.read(cx).measured_of(of).cost)
    };
    assert!(matches!(cost(&mut stage), Some(Cost::Read { .. })));
    // What each changed is read again, and what it cost isn't, yet stays.
    stage.pass(15_000);
    assert_eq!(stage.told().costs.borrow()[..2], [true, false]);
    assert!(matches!(cost(&mut stage), Some(Cost::Read { .. })));

    stage.press("Keep This One… feat/cart-claude");
    let asked = stage.asked();
    let [Does::Keep { worktree, title, detail }] = &asked[..] else { panic!("{asked:?}") };
    assert_eq!(worktree, Path::new("/work/shop-cart-claude"));
    assert!(!title.is_empty() && !detail.is_empty());
    // Until one is kept the others aren't offered to go.
    assert!(!stage.shows("Remove Worktree… feat/cart-codex"));
    stage.told().read.borrow_mut().tasks[0].is_kept = true;
    stage.cx.update(|_, cx| crate::changed(cx));
    stage.cx.run_until_parked();
    assert!(!stage.shows("Keep This One… feat/cart-codex"));
    stage.press("Remove Worktree… feat/cart-codex");
    assert_eq!(stage.asked(), [Does::Remove("/work/shop-cart-codex".into())]);
}

/// The same for a list of everything, read once when it is asked.
#[gpui::test]
fn the_tasks_and_checkouts_are_said_when_asked(cx: &mut TestAppContext) {
    use overterm_window::RowKind;
    let mut stage = Stage::new(cx, &["/work/shop-tax", "/work/shop/.worktrees/hand"]);
    let told = stage.told();
    let main = |path: &str, branch: &str| Worktree {
        path: path.into(),
        branch: Some(branch.into()),
        pull_request: None,
    };
    told.read.borrow_mut().main = Some(main("/work/shop", "main"));
    told.read.borrow_mut().worktrees = vec![main("/work/shop/.worktrees/hand", "fix/hand")];
    stage.pass(20_000);
    assert_eq!(*told.reads.borrow(), 0);
    let mut rows = stage.update(|it, window, cx| it.ask_rows(window, cx));
    let reading = rows.reading.pop().unwrap();
    assert!(rows.reading.is_empty(), "the comparison has none");
    let rows = stage.cx.foreground_executor().block_test(reading);
    let mut said: Vec<_> = rows.iter().map(|it| (it.kind, it.id.as_str())).collect();
    said.sort_by_key(|it| it.1);
    let expected = [
        (RowKind::Checkout, "checkout:/work/shop"),
        (RowKind::Checkout, "checkout:/work/shop/.worktrees/hand"),
        (RowKind::Task, "task:/work/shop-cart-claude"),
        (RowKind::Task, "task:/work/shop-cart-codex"),
        (RowKind::Task, "task:/work/shop-tax"),
    ];
    assert_eq!(said, expected, "one that was put away isn't there");
    stage.pass(20_000);
    assert_eq!(*told.reads.borrow(), 1, "and it isn't followed");
    let mut runs = |id: &str| {
        let row = rows.iter().find(|it| it.id == id).unwrap();
        stage.cx.update(|window, cx| row.run(window, cx));
        stage.cx.run_until_parked();
        (stage.front(), stage.asked())
    };
    let (tax, asked) = runs("task:/work/shop-tax");
    assert!(asked.is_empty());
    let (hand, asked) = runs("checkout:/work/shop/.worktrees/hand");
    assert!(asked.is_empty() && hand != tax);
    // A tab in a worktree below it is no tab of the first checkout.
    assert_eq!(runs("checkout:/work/shop").1, [Does::OpenNew("/work/shop".into())]);
    let codex = "/work/shop-cart-codex";
    assert_eq!(runs(&format!("task:{codex}")).1, [Does::Open(codex.into())]);
}
