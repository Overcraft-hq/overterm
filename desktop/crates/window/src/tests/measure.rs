//! What tabs cost the interface's thread; what the graphics card does isn't in
//! it. By hand:
//! `cargo test --release -p overterm-window -- --ignored --nocapture measure`

use std::time::{Duration, Instant};

use overterm_layout::TabId;

use super::pictures::Shot;

const ROUNDS: usize = 300;

/// A screenful of what a build prints.
fn screenful(round: usize) -> String {
    let line = |line: usize| {
        format!(
            "\x1b[1;32m   Compiling\x1b[0m a-crate-{line} v0.{round}.{line} \x1b[2m(/work/shop/\
             crates/a-crate-{line})\x1b[0m\r\n"
        )
    };
    (0..50).map(line).collect()
}

fn say(what: &str, mut took: Vec<Duration>) {
    took.sort();
    let at = |part: usize| took[(took.len() - 1) * part / 100].as_secs_f64() * 1000.0;
    println!("  {what}: {:.3} ms, {:.3} ms at most in 99 of 100", at(50), at(99));
}

#[test]
#[ignore = "run by hand, in release"]
fn measure_a_frame_beside_other_tabs() {
    for tabs in [1, 20] {
        let Some(mut shot) = Shot::new((1600.0, 1000.0), true) else { return };
        let ids: Vec<TabId> = (0..tabs).map(|_| shot.tab("$ ")).collect();
        let front = *ids.last().unwrap();
        println!("{tabs} tabs");
        let frames = |shot: &mut Shot| {
            shot.update(|it, _, cx| {
                let pane = it.tabs.get(front).unwrap().focused;
                it.panes[&pane].terminal().unwrap().read(cx).stats().frames
            })
        };
        // What is fed is drawn before `feed` is back: a test's window draws
        // when something in it changed.
        let printing = |shot: &mut Shot, id: TabId| {
            let fed = |round: usize| {
                let text = screenful(round);
                let begun = Instant::now();
                shot.feed(id, &text);
                begun.elapsed()
            };
            (0..ROUNDS).map(fed).collect::<Vec<_>>()
        };
        let before = frames(&mut shot);
        let took = printing(&mut shot, front);
        println!("  {} frames of {ROUNDS} screenfuls", frames(&mut shot) - before);
        say("a screenful in the tab in front, read and drawn", took);
        if tabs > 1 {
            let before = frames(&mut shot);
            let took = printing(&mut shot, ids[0]);
            println!("  {} frames of {ROUNDS} screenfuls", frames(&mut shot) - before);
            say("a screenful in a tab behind it, read", took);
        }
        let nothing = (0..ROUNDS).map(|_| {
            let begun = Instant::now();
            shot.update(|_, _, _| ());
            begun.elapsed()
        });
        say("nothing at all", nothing.collect());
        let whole = (0..ROUNDS).map(|_| {
            let begun = Instant::now();
            let draw = |window: &mut gpui::Window, cx: &mut gpui::App| {
                window.refresh();
                window.draw(cx).clear(cx);
            };
            shot.cx.update_window(shot.handle, |_, window, cx| draw(window, cx)).unwrap();
            begun.elapsed()
        });
        say("the whole window drawn anew", whole.collect());
        let kept = (0..ROUNDS).map(|_| {
            let begun = Instant::now();
            shot.update(|it, _, cx| drop(it.session(|_| None, |_| None, |_| None, cx)));
            begun.elapsed()
        });
        say("the window as it is kept", kept.collect());
    }
}

/// Asked twice with `/usr/bin/time -l`, `OVERTERM_TABS=1` and `=101`: what is
/// between them is a hundred tabs with 2,000 lines each.
#[test]
#[ignore = "run by hand, in release"]
fn measure_what_tabs_hold() {
    let tabs = std::env::var("OVERTERM_TABS").ok().and_then(|it| it.parse().ok()).unwrap_or(1);
    let Some(mut shot) = Shot::new((1600.0, 1000.0), true) else { return };
    for _ in 0..tabs {
        let id = shot.tab("$ ");
        (0..40).for_each(|round| shot.feed(id, &screenful(round)));
    }
    println!("{tabs} tabs");
}

/// The screens of agents that give no sign, read every three seconds.
#[test]
#[ignore = "run by hand, in release"]
fn measure_quiet_agents() {
    const PANES: usize = 40;
    let Some(mut shot) = Shot::new((1600.0, 1000.0), true) else { return };
    let ids: Vec<TabId> = (0..PANES).map(|_| shot.tab("$ ")).collect();
    for id in &ids {
        shot.update(|it, window, cx| it.go_to(*id, window, cx));
        shot.draw();
        shot.feed(*id, &screenful(0));
    }
    let panes: Vec<_> = shot.update(|it, _, _| {
        it.panes.values().filter_map(|it| it.terminal().cloned()).collect::<Vec<_>>()
    });
    let mut size = 0;
    let rounds = (0..ROUNDS).map(|_| {
        let shows =
            shot.cx.update(|cx| panes.iter().map(|it| it.read(cx).shows()).collect::<Vec<_>>());
        let begun = Instant::now();
        for show in shows {
            let (text, columns) = show();
            size = text.len();
            std::hint::black_box(overterm_agents::screen::Screen::new(&text, columns).asks());
        }
        begun.elapsed()
    });
    say(&format!("the screens of {PANES} panes read"), rounds.collect());
    println!("  {size} bytes each");
}

/// Every tab at once, each with a whole screen: drawn anew ten times a second
/// at most, and when one of them printed something.
#[test]
#[ignore = "run by hand, in release"]
fn measure_every_tab_at_once() {
    for tabs in [6, 20, 40] {
        let Some(mut shot) = Shot::new((1600.0, 1000.0), true) else { return };
        let ids: Vec<TabId> = (0..tabs).map(|_| shot.tab("$ ")).collect();
        for id in &ids {
            shot.update(|it, window, cx| it.go_to(*id, window, cx));
            shot.draw();
            shot.feed(*id, &screenful(0));
        }
        println!("{tabs} tabs");
        shot.update(|it, window, cx| it.toggle_peek(window, cx));
        let begun = Instant::now();
        shot.draw();
        println!("  the first time: {:.1} ms", begun.elapsed().as_secs_f64() * 1000.0);
        let peek = shot.update(|it, _, _| it.peek.as_ref().unwrap().view.clone());
        // As the app does it: what is kept of the cards stays, and a test's
        // window draws before `run_until_parked` is back.
        let look = |shot: &mut Shot| {
            let begun = Instant::now();
            shot.cx.update(|cx| peek.update(cx, |it, cx| it.look(cx)));
            shot.cx.run_until_parked();
            begun.elapsed()
        };
        look(&mut shot);
        let (mut one, mut all) = (Vec::new(), Vec::new());
        for round in 0..ROUNDS / 3 {
            shot.feed(ids[round % tabs], &screenful(round));
            one.push(look(&mut shot));
        }
        for round in 0..ROUNDS / 3 {
            ids.iter().for_each(|it| shot.feed(*it, &screenful(round)));
            all.push(look(&mut shot));
        }
        say("after a screenful in one of them", one);
        say("after one in each", all);
        let looks = (0..ROUNDS).map(|_| {
            let begun = Instant::now();
            shot.cx.update(|cx| peek.update(cx, |it, cx| it.look(cx)));
            begun.elapsed()
        });
        say("a look that finds nothing new", looks.collect());
    }
}

/// Issue-tracker#160's "20 tabs and 4 splits, smooth": twenty tabs, the one in
/// front split in four, each pane with a screen of a build; what a frame costs
/// the interface's thread when one pane prints, when all four do, when the
/// window is drawn anew, when a tab is switched to and back, and when the
/// panes are evened out. A frame at 60 Hz has 16.7 ms.
#[test]
#[ignore = "run by hand, in release"]
fn measure_twenty_tabs_and_four_splits() {
    use ghostty_config::{Action, NewSplit};
    let Some(mut shot) = Shot::new((1600.0, 1000.0), true) else { return };
    let ids: Vec<TabId> = (0..20).map(|_| shot.tab("$ ")).collect();
    let front = *ids.last().unwrap();
    for split in [NewSplit::Right, NewSplit::Down, NewSplit::Down] {
        let done = shot.update(|it, window, cx| it.perform(&Action::NewSplit(split), window, cx));
        assert!(done, "split");
    }
    let terminals: Vec<_> = shot.update(|it, _, _| {
        let leaves = it.tabs.get(front).unwrap().panes.leaves();
        leaves.iter().filter_map(|pane| it.panes[pane].terminal().cloned()).collect::<Vec<_>>()
    });
    assert_eq!(terminals.len(), 4, "four panes");
    let feed = |shot: &mut Shot, pane: usize, round: usize| {
        let terminal = terminals[pane].clone();
        let text = screenful(round);
        shot.update(|_, window, cx| {
            terminal.update(cx, |it, cx| it.feed(text.as_bytes(), window, cx));
        });
    };
    (0..4).for_each(|pane| feed(&mut shot, pane, 0));
    shot.draw();
    println!("20 tabs, the one in front split in 4");
    let one = (0..ROUNDS).map(|round| {
        let begun = Instant::now();
        feed(&mut shot, round % 4, round);
        begun.elapsed()
    });
    say("a screenful in one pane, read and drawn", one.collect());
    let all = (0..ROUNDS).map(|round| {
        let begun = Instant::now();
        (0..4).for_each(|pane| feed(&mut shot, pane, round));
        begun.elapsed()
    });
    say("a screenful in each of the four, read and drawn", all.collect());
    let whole = (0..ROUNDS).map(|_| {
        let begun = Instant::now();
        shot.draw();
        begun.elapsed()
    });
    say("the whole window drawn anew", whole.collect());
    let switch = (0..ROUNDS).map(|round| {
        let to = if round % 2 == 0 { ids[round % 19] } else { front };
        let begun = Instant::now();
        shot.update(|it, window, cx| it.go_to(to, window, cx));
        shot.draw();
        begun.elapsed()
    });
    say("to another tab and drawn", switch.collect());
    shot.update(|it, window, cx| it.go_to(front, window, cx));
    let even = (0..ROUNDS).map(|_| {
        let begun = Instant::now();
        shot.update(|it, window, cx| it.perform(&Action::EqualizeSplits, window, cx));
        shot.draw();
        begun.elapsed()
    });
    say("the panes evened out and drawn", even.collect());
}
