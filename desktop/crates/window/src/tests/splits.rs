//! The panes of a tab: split, gone between, closed, moved, and their bars.

use std::path::Path;

use ghostty_config::{Action, Config, Direction, GotoSplit, NewSplit, ResizeSplit};
use gpui::{
    Bounds, Modifiers, MouseButton, MouseDownEvent, Pixels, Point, TestAppContext, point, px,
};
use overterm_layout::{Axis, PaneId, SplitTree, TabId};
use overterm_platform::secure_input::SecureInput;
use overterm_terminal::TerminalSettings;

use super::support::{Stage, note};
use crate::commands::CopyMode;

const RIGHT: Action = Action::NewSplit(NewSplit::Right);
const DOWN: Action = Action::NewSplit(NewSplit::Down);

impl Stage {
    fn does(&mut self, action: &Action) {
        assert!(self.update(|it, window, cx| it.perform(action, window, cx)), "{action:?}");
    }

    fn drawn(&mut self, what: &str, id: PaneId) -> Option<Bounds<Pixels>> {
        self.cx.debug_bounds(String::leak(format!("{what} {}", id.number())))
    }

    fn leaves(&mut self, tab: TabId) -> Vec<PaneId> {
        self.read(|it, _| it.tabs.get(tab).unwrap().panes.leaves())
    }

    fn has_keyboard(&mut self, pane: PaneId) -> bool {
        let focus = self.read(|it, cx| it.panes[&pane].focus_handle(cx));
        self.cx.update(|window, _| focus.is_focused(window))
    }

    fn middle(&mut self, pane: PaneId) -> Point<Pixels> {
        self.drawn("pane", pane).expect("a pane that is drawn").center()
    }

    fn right_click(&mut self, at: Point<Pixels>) {
        self.cx.simulate_event(MouseDownEvent {
            position: at,
            button: MouseButton::Right,
            modifiers: Modifiers::default(),
            click_count: 1,
            first_mouse: false,
        });
        self.cx.run_until_parked();
    }

    fn ratio(&mut self, tab: TabId) -> f32 {
        self.read(|it, _| match it.tabs.get(tab).unwrap().panes {
            SplitTree::Split { ratio, .. } => ratio,
            SplitTree::Leaf(_) => panic!("one pane"),
        })
    }
}

/// A tab in two, `[left, right]`, the right one with the keyboard.
fn two(cx: &mut TestAppContext) -> (Stage, TabId, [PaneId; 2]) {
    let mut stage = Stage::new(cx, 1);
    let tab = stage.ids()[0];
    stage.does(&RIGHT);
    stage.title(tab, "right");
    let panes = stage.leaves(tab).try_into().unwrap();
    (stage, tab, panes)
}

#[gpui::test]
fn a_split_is_beside_its_pane_in_its_folder(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    let tab = stage.ids()[0];
    let folder = if cfg!(windows) { "/C:/work/shop" } else { "/work/shop" };
    stage.feed(tab, &format!("\x1b]7;file://localhost{folder}\x07"));
    let first = stage.pane_id(tab);
    stage.does(&RIGHT);
    let panes = stage.leaves(tab);
    assert_eq!((panes.len(), panes[0]), (2, first));
    let opened = stage.host.opened.borrow().last().cloned().unwrap();
    let wanted = folder.trim_start_matches(if cfg!(windows) { "/" } else { "" });
    assert_eq!(opened.as_deref(), Some(Path::new(wanted)));
    assert!(stage.has_keyboard(panes[1]));
    // Beside one another, a line between them.
    let [left, right] = [panes[0], panes[1]].map(|it| stage.drawn("pane", it).unwrap());
    assert_eq!((left.right() + px(1.0), left.top()), (right.left(), right.top()));
    assert_eq!(
        left.size,
        stage.read(|it, _| {
            let all = it.area.get().size;
            gpui::size(px((f32::from(all.width) - 1.0) / 2.0).round(), all.height)
        })
    );
    stage.does(&DOWN);
    let panes = stage.leaves(tab);
    let below = stage.drawn("pane", panes[2]).unwrap();
    assert_eq!(below.left(), right.left());
    assert!(below.top() > right.top());
    // The two without the keyboard are dimmed.
    assert!(stage.drawn("dim", panes[0]).is_some() && stage.drawn("dim", panes[1]).is_some());
    assert!(stage.drawn("dim", panes[2]).is_none());
}

#[gpui::test]
fn the_best_fit_goes_along_the_longer_side(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    let tab = stage.ids()[0];
    let axis = |tree: &SplitTree<PaneId>| match tree {
        SplitTree::Split { axis, .. } => *axis,
        SplitTree::Leaf(_) => panic!("one pane"),
    };
    stage.does(&Action::NewSplit(NewSplit::Auto));
    stage.does(&Action::NewSplit(NewSplit::Auto));
    let tree = stage.read(|it, _| it.tabs.get(tab).unwrap().panes.clone());
    let SplitTree::Split { axis: first, second, .. } = &tree else { panic!("one pane") };
    assert_eq!((*first, axis(second)), (Axis::Horizontal, Axis::Vertical));
}

#[gpui::test]
fn the_tab_is_about_the_pane_with_the_keyboard(cx: &mut TestAppContext) {
    let (mut stage, tab, [left, right]) = two(cx);
    assert_eq!(stage.selected(), "right");
    stage.does(&Action::GotoSplit(GotoSplit::Left));
    assert_eq!(stage.selected(), "tab 1");
    assert!(stage.has_keyboard(left));
    // Nothing is further left.
    stage.does(&Action::GotoSplit(GotoSplit::Left));
    assert_eq!(stage.pane_id(tab), left);
    stage.does(&Action::GotoSplit(GotoSplit::Next));
    stage.does(&Action::GotoSplit(GotoSplit::Next));
    assert_eq!(stage.pane_id(tab), left);
    // By a press in it, and on its bar.
    let at = stage.middle(right);
    stage.click(at);
    assert_eq!((stage.pane_id(tab), stage.selected()), (right, "right".into()));
    assert!(stage.has_keyboard(right));
    let bar = stage.drawn("bar", left).unwrap();
    stage.click(point(bar.left() + px(30.0), bar.center().y));
    assert_eq!(stage.pane_id(tab), left);
    assert!(stage.has_keyboard(left));
    // Back is to a pane too.
    let back = if cfg!(target_os = "macos") { "ctrl-cmd-[" } else { "ctrl-{" };
    stage.cx.simulate_keystrokes(back);
    assert_eq!(stage.pane_id(tab), right);
    assert!(stage.has_keyboard(right));
}

#[gpui::test]
fn a_keys_own_pane_is_the_one_it_is_pressed_in(cx: &mut TestAppContext) {
    let (mut stage, tab, [left, _]) = two(cx);
    // Ghostty's keys, as the app has them.
    let config = Config { keybinds: TerminalSettings::keys(), ..Config::default() };
    let settings = TerminalSettings::of(&config, "", crate::performs);
    stage.update(|it, window, cx| it.apply(&settings, window, cx));
    stage.does(&Action::GotoSplit(GotoSplit::Left));
    let key = if cfg!(target_os = "macos") { "cmd-shift-d" } else { "ctrl-shift-e" };
    stage.cx.simulate_keystrokes(key);
    let panes = stage.leaves(tab);
    assert_eq!(panes.len(), 3);
    // Right under it, and not under the other.
    assert_eq!((panes[0], stage.pane_id(tab)), (left, panes[1]));
}

#[gpui::test]
fn zoomed_a_pane_is_alone(cx: &mut TestAppContext) {
    let (mut stage, tab, [left, right]) = two(cx);
    stage.does(&Action::ToggleSplitZoom);
    let all = stage.read(|it, _| it.area.get());
    assert_eq!(stage.drawn("pane", right), Some(all));
    let pane = stage.read(|it, _| it.panes[&left].terminal().unwrap().clone());
    let before = stage.cx.update(|_, cx| pane.read(cx).stats().frames);
    stage.cx.update(|window, cx| pane.update(cx, |it, cx| it.feed(b"more\r\n", window, cx)));
    stage.cx.run_until_parked();
    assert_eq!(stage.cx.update(|_, cx| pane.read(cx).stats().frames), before);
    let zoomed = |stage: &mut Stage| stage.read(|it, _| it.tabs.get(tab).unwrap().zoomed);
    // To another is to see it.
    stage.does(&Action::GotoSplit(GotoSplit::Left));
    assert_eq!(zoomed(&mut stage), None);
    assert!(stage.has_keyboard(left));
    stage.does(&Action::ToggleSplitZoom);
    assert_eq!(zoomed(&mut stage), Some(left));
    stage.does(&Action::ToggleSplitZoom);
    assert_eq!(zoomed(&mut stage), None);
    // So is a new one.
    stage.does(&Action::ToggleSplitZoom);
    stage.does(&DOWN);
    assert_eq!(zoomed(&mut stage), None);
    assert_eq!(stage.leaves(tab).len(), 3);
}

#[gpui::test]
fn an_idle_pane_closes_unasked(cx: &mut TestAppContext) {
    let (mut stage, tab, [left, right]) = two(cx);
    stage.does(&Action::CloseSurface);
    assert_eq!(stage.question(), None);
    assert_eq!(stage.leaves(tab), [left]);
    assert!(stage.has_keyboard(left));
    assert_eq!(stage.selected(), "tab 1");
    assert!(stage.read(|it, _| !it.panes.contains_key(&right)));
    // The last one is the tab, which always asks.
    stage.does(&Action::CloseSurface);
    assert!(stage.question().unwrap().0.starts_with("Close “tab 1”?"));
}

#[gpui::test]
fn a_pane_that_runs_something_asks(cx: &mut TestAppContext) {
    let (mut stage, tab, [left, _]) = two(cx);
    stage.runs(tab);
    stage.does(&Action::CloseSurface);
    let question = stage.question().unwrap();
    assert_eq!(question.0, "Close this pane?");
    assert_eq!(question.1, "Something is still running in it. Closing kills it.");
    stage.answer("Cancel");
    assert_eq!(stage.leaves(tab).len(), 2);
    stage.does(&Action::CloseSurface);
    stage.answer("Close Pane");
    assert_eq!(stage.leaves(tab), [left]);
    // The whole tab, by the key for it, asks for all that is in it.
    stage.does(&RIGHT);
    stage.runs(tab);
    stage.does(&Action::GotoSplit(GotoSplit::Previous));
    stage.does(&Action::CloseTab(ghostty_config::CloseTab::This));
    assert!(stage.question().unwrap().1.starts_with("Still running: “tab 1”."));
}

#[gpui::test]
fn a_file_with_something_unsaved_is_asked_about_in_a_split_too(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    let file = stage.note("/work/a.rs");
    let tab = stage.ids()[1];
    let of_file = stage.pane_id(tab);
    stage.does(&RIGHT);
    assert_eq!(stage.host.opened.borrow().last().unwrap().as_deref(), Some(Path::new("/work")));
    // Asked for again it is where it was, with the keyboard.
    stage.note("/work/a.rs");
    assert!(stage.has_keyboard(of_file));
    assert_eq!(stage.selected(), "a.rs");
    note(&file).unsaved.set(true);
    stage.does(&Action::CloseSurface);
    assert_eq!((note(&file).asked.get(), stage.leaves(tab).len()), (1, 2));
    note(&file).may_close.set(true);
    stage.does(&Action::CloseSurface);
    assert_eq!(stage.leaves(tab).len(), 1);
    assert_ne!(stage.selected(), "a.rs");
}

#[gpui::test]
fn a_shell_that_ends_takes_only_its_pane(cx: &mut TestAppContext) {
    let (mut stage, tab, [left, right]) = two(cx);
    stage.does(&Action::GotoSplit(GotoSplit::Left));
    stage.update(|it, window, cx| it.pane_ended(right, window, cx));
    assert_eq!((stage.leaves(tab), stage.selected()), (vec![left], "tab 1".into()));
    // In a tab behind it is the same.
    stage.does(&RIGHT);
    let split = stage.pane_id(tab);
    stage.update(|it, window, cx| it.new_tab(window, cx));
    let front = stage.ids()[1];
    stage.update(|it, window, cx| it.pane_ended(split, window, cx));
    assert_eq!(stage.titles()[0], "tab 1");
    let keyboard = stage.pane_id(front);
    assert!(stage.has_keyboard(keyboard));
    stage.update(|it, window, cx| it.pane_ended(left, window, cx));
    assert_eq!(stage.ids(), [front]);
}

#[gpui::test]
fn a_line_is_dragged_from_where_it_is_held(cx: &mut TestAppContext) {
    let (mut stage, tab, [left, right]) = two(cx);
    let line = stage.cx.debug_bounds("divider 0").unwrap();
    assert_eq!(line.size.width, px(9.0));
    // Held two pixels beside it: it doesn't jump under the pointer.
    let from = point(line.center().x + px(2.0), line.center().y);
    let before = stage.drawn("pane", left).unwrap().size.width;
    stage.press(from, 1);
    stage.move_to(from);
    stage.cx.run_until_parked();
    assert_eq!(stage.drawn("pane", left).unwrap().size.width, before);
    stage.move_to(point(from.x - px(100.0), from.y));
    stage.cx.run_until_parked();
    assert_eq!(stage.drawn("pane", left).unwrap().size.width, before - px(100.0));
    // Over the other pane, the line it holds hears of it alone.
    assert_eq!(stage.pane_id(tab), right);
    stage.move_to(point(px(0.0), from.y));
    stage.release(point(px(0.0), from.y), 1);
    // None is made to disappear.
    assert!((stage.ratio(tab) - 0.05).abs() < 0.001);
    stage.move_to(from);
    assert!((stage.ratio(tab) - 0.05).abs() < 0.001);
}

#[gpui::test]
fn the_keys_make_a_pane_larger(cx: &mut TestAppContext) {
    let (mut stage, tab, [left, _]) = two(cx);
    let before = stage.drawn("pane", left).unwrap().size.width;
    stage.does(&Action::ResizeSplit(ResizeSplit { direction: Direction::Right, by: 40 }));
    let after = stage.drawn("pane", left).unwrap().size.width;
    assert!((after - before - px(40.0)).abs() <= px(1.0), "{before} {after}");
    stage.does(&Action::EqualizeSplits);
    assert_eq!(stage.drawn("pane", left).unwrap().size.width, before);
    assert!((stage.ratio(tab) - 0.5).abs() < 0.001);
}

#[gpui::test]
fn what_needs_a_split_is_the_programs_without_one(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    let split = [
        Action::GotoSplit(GotoSplit::Left),
        Action::ToggleSplitZoom,
        Action::EqualizeSplits,
        Action::ResizeSplit(ResizeSplit { direction: Direction::Up, by: 10 }),
    ];
    for action in &split {
        assert!(!stage.read(|it, _| it.can(action)), "{action:?}");
    }
    stage.does(&RIGHT);
    for action in &split {
        assert!(stage.read(|it, _| it.can(action)), "{action:?}");
    }
}

#[gpui::test]
fn the_menu_of_a_pane(cx: &mut TestAppContext) {
    let (mut stage, tab, [left, right]) = two(cx);
    let at = stage.middle(left);
    stage.right_click(at);
    // It is about the one it is asked on.
    assert_eq!(stage.pane_id(tab), left);
    let common = [
        "Split Right",
        "Split Down",
        "Split Best Fit",
        "-",
        "Zoom Pane",
        "Equalize Panes",
        "Swap with Next Pane",
        "Rotate Split",
        "Move Pane to New Tab",
        "-",
        "Rename Pane…",
    ];
    let mut wanted = vec!["(Copy)", "Paste", "Select All", "-"];
    wanted.extend(["(Ask an Agent About the Selection)", "-"]);
    wanted.extend(common);
    wanted.extend(["Clear the Screen", "Copy Mode", "-", "Close Pane"]);
    assert_eq!(stage.menu(), wanted);
    stage.choose("Swap with Next Pane");
    assert_eq!(stage.leaves(tab), [right, left]);
    assert!(stage.has_keyboard(left));
    let bar = stage.drawn("bar", left).unwrap().center();
    stage.right_click(bar);
    stage.choose("Rotate Split");
    let [above, below] = [right, left].map(|it| stage.drawn("pane", it).unwrap());
    assert_eq!((above.left(), above.bottom() + px(1.0)), (below.left(), below.top()));
    stage.right_click(bar);
    stage.choose("Close Pane");
    assert_eq!(stage.leaves(tab).len(), 1);
}

#[gpui::test]
fn a_pane_moves_to_a_tab_of_its_own(cx: &mut TestAppContext) {
    let (mut stage, tab, [left, right]) = two(cx);
    stage.update(|it, window, cx| it.new_tab(window, cx));
    stage.update(|it, window, cx| it.go_to(tab, window, cx));
    let terminal = stage.pane(tab).entity_id();
    stage.update(|it, window, cx| it.move_pane_out(right, window, cx));
    let ids = stage.ids();
    assert_eq!((ids.len(), ids[0]), (3, tab));
    assert_eq!(stage.leaves(tab), [left]);
    // The same terminal, right after the tab it was in, and in front.
    assert_eq!(stage.pane(ids[1]).entity_id(), terminal);
    assert_eq!((stage.selected(), stage.titles()[0].clone()), ("right".into(), "tab 1".into()));
    assert!(stage.has_keyboard(right));
    // One alone has nowhere to go.
    stage.update(|it, window, cx| it.move_pane_out(right, window, cx));
    assert_eq!(stage.ids(), ids);
}

#[gpui::test]
fn a_pane_is_given_a_name(cx: &mut TestAppContext) {
    let (mut stage, _, [left, right]) = two(cx);
    let named = |stage: &mut Stage, id| stage.read(|it, _| it.panes[&id].name.clone());
    let bar = stage.drawn("bar", left).unwrap();
    let at = point(bar.left() + px(30.0), bar.center().y);
    stage.click(at);
    stage.press(at, 2);
    stage.release(at, 2);
    stage.cx.simulate_input("server");
    // A press in what is typed is not one on the bar.
    stage.click(at);
    assert!(stage.read(|it, _| it.name_of(left).is_some()));
    stage.cx.simulate_keystrokes("enter");
    assert_eq!(named(&mut stage, left).as_deref(), Some("server"));
    assert!(stage.has_keyboard(left));
    // Emptied, it says again what runs there.
    stage.update(|it, window, cx| it.begin_rename(left, window, cx));
    stage.cx.simulate_keystrokes("backspace enter");
    assert_eq!(named(&mut stage, left), None);
    stage.update(|it, window, cx| it.begin_rename(right, window, cx));
    stage.cx.simulate_input("logs");
    stage.cx.simulate_keystrokes("escape");
    assert_eq!(named(&mut stage, right), None);
    // One that ends while it is named.
    stage.update(|it, window, cx| it.begin_rename(right, window, cx));
    stage.update(|it, window, cx| it.pane_ended(right, window, cx));
    assert!(stage.has_keyboard(left));
}

#[gpui::test]
fn the_mark_is_on_the_pane_that_raised_it(cx: &mut TestAppContext) {
    let (mut stage, tab, [left, right]) = two(cx);
    stage.update(|it, window, cx| it.new_tab(window, cx));
    let terminal = stage.read(|it, _| it.panes[&left].terminal().unwrap().clone());
    let says = b"\x1b]9;Ready for you\x07";
    stage.cx.update(|window, cx| terminal.update(cx, |it, cx| it.feed(says, window, cx)));
    stage.cx.run_until_parked();
    let told = stage.read(|it, _| {
        let tab = it.tabs.get(tab).unwrap();
        (tab.activity.needs_attention(), tab.told_by(), tab.focused)
    });
    assert_eq!(told, (true, left, right));
    // Who is led there from elsewhere has the keyboard in that one.
    stage.cx.update(|_, cx| cx.defer(move |cx| crate::go_to_tab(tab, cx)));
    stage.cx.run_until_parked();
    assert!(stage.has_keyboard(left));
    assert_eq!(stage.read(|it, _| it.tabs.get(tab).unwrap().focused), left);
}

/// While what is typed is kept from other apps the pane's bar has a lock.
#[gpui::test]
fn the_bar_says_that_the_keyboard_is_kept(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    let tab = stage.ids()[0];
    let (pane, id) = (stage.pane(tab), stage.pane_id(tab));
    stage.does(&RIGHT);
    let lock = |stage: &mut Stage| {
        stage.cx.run_until_parked();
        stage.cx.debug_bounds("guarded")
    };
    pane.update_in(&mut stage.cx, |pane, window, cx| {
        let settings = TerminalSettings { secure_input: true, ..TerminalSettings::default() };
        pane.apply(settings, window, cx);
        pane.guard_with(SecureInput::with(|_| true), cx);
    });
    assert_eq!(lock(&mut stage), None, "the other one has the keyboard");
    stage.update(|it, window, cx| it.go_to_pane(id, window, cx));
    let at = lock(&mut stage).unwrap();
    let whole = stage.drawn("pane", id).unwrap();
    assert!(whole.contains(&at.center()), "{at:?} in {whole:?}");
    pane.update_in(&mut stage.cx, |pane, window, cx| {
        pane.apply(TerminalSettings::default(), window, cx);
    });
    assert_eq!(lock(&mut stage), None);
}

/// A pane read with the keyboard says so in its bar, and a press on that is the way out.
#[gpui::test]
fn the_bar_says_that_a_pane_is_in_copy_mode(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    let tab = stage.ids()[0];
    let (pane, id) = (stage.pane(tab), stage.pane_id(tab));
    stage.feed(tab, "some words");
    let is_on = |stage: &mut Stage| {
        stage.cx.run_until_parked();
        let is_on = pane.read_with(&stage.cx, |it, _| it.is_in_copy_mode());
        let says = stage.cx.debug_bounds("in copy mode");
        assert_eq!(says.is_some(), is_on);
        says
    };
    assert_eq!(is_on(&mut stage), None);
    stage.cx.dispatch_action(CopyMode);
    let at = is_on(&mut stage).unwrap();
    assert!(stage.drawn("pane", id).unwrap().contains(&at.center()));
    stage.click(at.center());
    assert_eq!(is_on(&mut stage), None);
    stage.cx.simulate_keystrokes("x");
    let written = pane.update(&mut stage.cx, |it, _| it.written());
    assert_eq!(written, b"x", "the keyboard is in the terminal");
    // The same command is out as well, and a pane that is stopped is out of it.
    stage.cx.dispatch_action(CopyMode);
    stage.cx.dispatch_action(CopyMode);
    assert_eq!(is_on(&mut stage), None);
    stage.cx.dispatch_action(CopyMode);
    stage.update(|it, window, cx| it.suspend(tab, window, cx));
    assert_eq!(is_on(&mut stage), None);
    assert!(!stage.update(|it, _, cx| it.can_copy_mode(cx)), "nor can it be gone into");
}
