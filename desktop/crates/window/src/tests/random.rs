use ghostty_config::{Action, CloseTab};
use gpui::{TestAppContext, point};

use super::support::Stage;

/// The same numbers for the same seed, on every machine.
struct Dice(u64);

impl Dice {
    fn below(&mut self, end: usize) -> usize {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963);
        usize::try_from(self.0 >> 33).unwrap() % end
    }

    fn one<T: Clone>(&mut self, of: &[T]) -> T {
        of[self.below(of.len())].clone()
    }
}

/// What must be so whatever was done.
fn holds(stage: &mut Stage, done: &[(usize, Option<usize>)]) {
    stage.cx.run_until_parked();
    let front = stage.read(|it, cx| {
        let tabs: Vec<_> =
            it.tabs.iter().chain(it.tabs.closing().iter().map(|it| &it.tab)).collect();
        // A pane for each leaf of a tab, and none left behind.
        let leaves: Vec<_> = tabs.iter().flat_map(|it| it.panes.leaves()).collect();
        assert_eq!(leaves.len(), it.panes.len());
        assert!(leaves.iter().all(|leaf| it.panes.contains_key(leaf)));
        let pinned = it.tabs.iter().take_while(|it| it.is_pinned()).count();
        assert_eq!(pinned, it.tabs.iter().filter(|it| it.is_pinned()).count());
        let selected = it.tabs.selected()?;
        assert!(it.tabs.is_drawn(selected.id));
        it.panes[&selected.focused].focus_handle(cx)
    });
    if let Some(front) = front {
        assert!(
            stage.cx.update(|window, _| front.is_focused(window)),
            "the keyboard is lost: {done:?}"
        );
    }
}

#[gpui::test]
fn whatever_is_done_to_the_tabs(cx: &mut TestAppContext) {
    for seed in 1..=12 {
        run(&mut Stage::new(cx, 3), &mut Dice(seed));
    }
}

fn run(stage: &mut Stage, dice: &mut Dice) {
    let mut done = Vec::new();
    for _ in 0..60 {
        let ids = stage.ids();
        let one = dice.one(&ids);
        let what = dice.below(13);
        done.push((what, ids.iter().position(|it| *it == one)));
        match what {
            0 | 1 if ids.len() < 9 => {
                stage.update(|it, window, cx| it.new_tab(window, cx));
            }
            2 => {
                stage.note(dice.one(&["/work/a.rs", "/work/b.rs"]));
            }
            3 => stage.update(|it, window, cx| it.select(one, window, cx)),
            4 => stage.update(|it, window, cx| {
                let pinned = it.tabs.get(one).unwrap().is_pinned();
                it.tabs.set_pinned(one, !pinned);
                it.settle(window, cx);
            }),
            5 if ids.len() > 1 => {
                let pane = stage.pane_id(one);
                let is_terminal = stage.read(|it, _| it.panes[&pane].terminal().is_some());
                if is_terminal && dice.below(2) == 0 {
                    stage.runs(one);
                }
                stage.close(one);
                if stage.question().is_some() {
                    stage.answer(if dice.below(5) == 0 { "Cancel" } else { "Close Tab" });
                }
            }
            6 => stage.update(|it, window, cx| it.reopen(window, cx)),
            7 => {
                let action = [
                    Action::NextTab,
                    Action::PreviousTab,
                    Action::GotoTab(2),
                    Action::LastTab,
                    Action::MoveTab(1),
                    Action::MoveTab(-1),
                    Action::CloseTab(CloseTab::This),
                ];
                let action = dice.one(&action);
                if ids.len() > 1 {
                    stage.update(|it, window, cx| it.perform(&action, window, cx));
                    if stage.question().is_some() {
                        stage.answer("Close Tab");
                    } else if !stage.menu().is_empty() {
                        stage.cx.simulate_keystrokes("escape");
                    }
                }
            }
            8 => {
                let (from, to) = (stage.name_of(one), dice.one(&ids));
                let to = stage.place(to).center();
                stage.press(from, 1);
                stage.move_to(point((from.x + to.x) / 2.0, from.y));
                stage.move_to(to);
                stage.release(to, 1);
            }
            9 => {
                stage.update(|it, window, cx| it.begin_rename(one, window, cx));
                stage.cx.simulate_input("name");
                stage.cx.simulate_keystrokes("enter");
            }
            10 => {
                stage.cx.executor().advance_clock(std::time::Duration::from_secs(20));
            }
            11 => stage.update(|it, window, cx| it.step(-1, window, cx)),
            _ => stage.update(|it, window, cx| it.step(1, window, cx)),
        }
        holds(stage, &done);
    }
}
