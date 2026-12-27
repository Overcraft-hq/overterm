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
            shot.update(|it, _, cx| drop(it.session(|_| None, cx)));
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
