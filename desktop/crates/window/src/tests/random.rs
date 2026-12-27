use ghostty_config::{Action, CloseTab, GotoSplit, NewSplit};
use gpui::{TestAppContext, point};
use overterm_layout::{GroupId, Tab};

use super::support::Stage;
use crate::groups::Under;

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
        for tab in tabs {
            assert!(tab.panes.contains(tab.focused), "{done:?}");
            // Alone is only what has others, and what you are in.
            assert!(tab.zoomed.is_none_or(|it| tab.is_split() && it == tab.focused), "{done:?}");
        }
        let pinned = it.tabs.iter().take_while(|it| it.is_pinned()).count();
        assert_eq!(pinned, it.tabs.iter().filter(|it| it.is_pinned()).count());
        // An island is one run of tabs, and has some.
        let runs: Vec<_> = it.tabs.sections().iter().filter_map(|it| it.group).collect();
        assert!(runs.iter().enumerate().all(|(at, it)| !runs[..at].contains(it)), "{done:?}");
        let shown = it.tabs.groups().iter().filter(|it| !it.is_stashed()).count();
        assert_eq!(runs.len(), shown, "{done:?}");
        // What is asked is asked of one that is there.
        let asked = it.under.as_ref().map(Under::group);
        assert!(asked.is_none_or(|id| it.tabs.group(id).is_some()));
        let selected = it.tabs.selected()?;
        // Unless every island is folded.
        assert!(it.tabs.is_drawn(selected.id) || it.tabs.drawn().is_empty(), "{done:?}");
        Some(it.panes[&selected.focused].focus_handle(cx))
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
        let what = dice.below(30);
        let islands: Vec<GroupId> =
            stage.read(|it, _| it.tabs.groups().iter().map(|it| it.id).collect());
        done.push((what, ids.iter().position(|it| *it == one)));
        match what {
            0 | 1 if ids.len() < 9 => {
                stage.update(|it, window, cx| it.new_tab(window, cx));
            }
            2 => {
                stage.note(dice.one(&["/work/a.rs", "/work/b.rs"]));
            }
            3 => stage.update(|it, window, cx| it.go_to(one, window, cx)),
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
            8 if stage.is_seen(one) => {
                let drawn = stage.read(|it, _| it.tabs.drawn());
                let (from, to) = (stage.name_of(one), dice.one(&drawn));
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
            13 | 14 => {
                let more = dice.one(&ids);
                stage.update(|it, window, cx| it.group_tabs(&[one, more], window, cx));
                if dice.below(2) == 0 {
                    stage.cx.simulate_input("name");
                }
                stage.cx.simulate_keystrokes("escape escape");
            }
            15..=21 if !islands.is_empty() => {
                let island = dice.one(&islands);
                stage.update(|it, window, cx| match what {
                    15 => it.fold(island, window, cx),
                    16 => it.stash(island, window, cx),
                    17 => it.unstash(island, window, cx),
                    18 => it.toggle_focus(island, window, cx),
                    19 => {
                        it.tabs.add_to_group(&[one], island);
                        it.settle(window, cx);
                    }
                    20 => it.new_tab_in(island, window, cx),
                    _ => {
                        it.tabs.ungroup(island);
                        it.settle(window, cx);
                    }
                });
            }
            22..=29 => {
                let panes = stage.read(|it, _| it.tabs.get(one).unwrap().panes.leaves());
                let pane = dice.one(&panes);
                match what {
                    22 | 23 if panes.len() < 5 => {
                        let to = dice.one(&[NewSplit::Right, NewSplit::Down, NewSplit::Auto]);
                        stage.update(|it, window, cx| {
                            it.go_to_pane(pane, window, cx);
                            assert!(it.perform(&Action::NewSplit(to), window, cx));
                        });
                    }
                    24 => stage.update(|it, window, cx| it.go_to_pane(pane, window, cx)),
                    25 if ids.len() < 9 => {
                        stage.update(|it, window, cx| it.move_pane_out(pane, window, cx));
                    }
                    26 if panes.len() > 1 => {
                        stage.update(|it, window, cx| it.pane_ended(pane, window, cx));
                    }
                    27 if panes.len() > 1 => {
                        stage.update(|it, window, cx| it.close_pane(pane, window, cx));
                        if stage.question().is_some() {
                            stage.answer(dice.one(&["Close Pane", "Cancel"]));
                        }
                    }
                    _ => {
                        let next = Action::GotoSplit(GotoSplit::Next);
                        let action = dice.one(&[Action::ToggleSplitZoom, next]);
                        let split =
                            stage.read(|it, _| it.tabs.selected().is_some_and(Tab::is_split));
                        assert_eq!(stage.read(|it, _| it.can(&action)), split);
                        stage.update(|it, window, cx| it.perform(&action, window, cx));
                    }
                }
            }
            _ => stage.update(|it, window, cx| it.step(1, window, cx)),
        }
        holds(stage, &done);
    }
}
