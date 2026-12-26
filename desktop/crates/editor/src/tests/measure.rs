//! How long the interface is held, with a text as large as they get. Run by
//! hand, in release (docs/rust.md, The editor):
//!
//! `OVERTERM_MEASURE=<file> cargo test --release -p overterm-editor -- \
//!  --ignored --nocapture measure`

use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui::Focusable as _;
use overterm_text::Document;

use super::pictures::Stage;
use crate::pane::Read;
use crate::{EditorPane, Look, Options};

struct Times(Vec<Duration>);

impl Times {
    fn of(count: usize, mut once: impl FnMut()) -> Self {
        let mut times: Vec<_> = (0..count)
            .map(|_| {
                let start = Instant::now();
                once();
                start.elapsed()
            })
            .collect();
        times.sort();
        Self(times)
    }

    fn say(&self, what: &str) {
        let at = |part: f64| {
            let index = ((self.0.len() - 1) as f64 * part) as usize;
            self.0[index].as_secs_f64() * 1e3
        };
        println!("{what:<44} {:8.2} ms, at worst {:8.2} ms", at(0.5), at(1.0));
    }
}

fn once<R>(what: &str, what_is_done: impl FnOnce() -> R) -> R {
    let start = Instant::now();
    let result = what_is_done();
    println!("{what:<44} {:8.2} ms", start.elapsed().as_secs_f64() * 1e3);
    result
}

/// The rest of a text comes to the view.
fn fill(stage: &mut Stage) {
    let mut times = Vec::new();
    let begun = Instant::now();
    while stage.update(|pane, _, _| pane.filling.is_some()) {
        let start = Instant::now();
        stage.update(|pane, window, cx| pane.fill_more(window, cx));
        times.push(start.elapsed());
        stage.frame_only();
    }
    if !times.is_empty() {
        times.sort();
        let count = times.len();
        Times(times).say(&format!("  {count} pieces more, one"));
        println!(
            "  all of them, with a frame each {:16.0} ms",
            begun.elapsed().as_secs_f64() * 1e3
        );
    }
}

#[test]
#[ignore = "run by hand, with a large file"]
fn measure() {
    let path = PathBuf::from(std::env::var_os("OVERTERM_MEASURE").expect("OVERTERM_MEASURE"));
    println!("{}", path.display());
    // Never the file itself.
    let copy = tempfile::tempdir().unwrap();
    let file = copy.path().join(path.file_name().unwrap());
    std::fs::copy(&path, &file).unwrap();
    let mut stage = Stage::new((1200., 800.), |window, cx| {
        EditorPane::with_text("", Options::default(), Look::default(), window, cx)
    })
    .expect("a renderer");

    let read =
        once("read, beside the interface", || Read::of(Document::open(&file).unwrap(), None));
    once("its beginning given to the view", || {
        stage.update(|pane, window, cx| pane.take(read, window, cx));
    });
    once("the first frame", || stage.frame_only());
    fill(&mut stage);
    once("its colours, beside the interface", || {
        stage.settle();
    });
    Times::of(20, || stage.frame_only()).say("a frame again");
    let len = stage.update(|pane, _, _| pane.text().len());
    for (place, at) in [("at the start", 0), ("in the middle", len / 2), ("at the end", len)] {
        println!("{place}");
        stage.update(|pane, _, cx| pane.select(&[at..at], cx));
        stage.settle();
        Times::of(100, || {
            stage.update(|pane, window, cx| pane.type_text(None, "x", window, cx));
        })
        .say("  a key");
        Times::of(100, || {
            stage.update(|pane, window, cx| pane.type_text(None, "y", window, cx));
            stage.frame_only();
        })
        .say("  a key and its frame");
        Times::of(20, || {
            stage.update(|pane, window, cx| pane.undo(&gpui_base::input::Undo, window, cx));
        })
        .say("  undo");
        stage.settle();
    }
    let mut at = 0.0;
    Times::of(200, || {
        at += 4_000.0;
        stage.update(|pane, _, cx| {
            pane.view.update(cx, |view, cx| view.set_scroll_y_f64(-at, cx));
        });
        stage.frame_only();
    })
    .say("scrolled five screens at once, a frame");
    Times::of(200, || {
        at += 60.0;
        stage.update(|pane, _, cx| {
            pane.view.update(cx, |view, cx| view.set_scroll_y_f64(-at, cx));
        });
        stage.frame_only();
    })
    .say("scrolled three lines, a frame");
    stage.settle();
    stage.update(|pane, window, cx| {
        pane.select(&[0..0], cx);
        pane.find(window, cx);
        pane.look_for("let", window, cx);
    });
    once("found, beside the interface", || {
        while stage.update(|pane, _, _| pane.search.as_ref().unwrap().is_looking()) {
            stage.cx.run_until_parked();
        }
    });
    println!("  {}", stage.update(|pane, _, _| pane.search.as_ref().unwrap().count()));
    Times::of(50, || stage.frame_only()).say("a frame with what was found");
    Times::of(50, || {
        stage.update(|pane, window, cx| pane.choose(true, window, cx));
        stage.frame_only();
    })
    .say("the next one, and its frame");
    stage.update(|pane, window, cx| window.focus(&pane.focus_handle(cx), cx));
    Times::of(50, || {
        stage.update(|pane, window, cx| pane.type_text(None, "z", window, cx));
        stage.frame_only();
    })
    .say("a key and its frame, the bar open");
    once("an indented whole", || {
        stage.update(|pane, window, cx| {
            let all = 0..pane.text().len();
            pane.select(&[all], cx);
            pane.indent(&gpui_base::input::Indent, window, cx);
        });
    });
    fill(&mut stage);
    once("and undone", || {
        stage.update(|pane, window, cx| pane.undo(&gpui_base::input::Undo, window, cx));
    });
    fill(&mut stage);
    once("another's text in its place", || {
        stage.update(|pane, window, cx| pane.set_text("one\ntwo\n", window, cx));
    });
    once("and undone", || {
        stage.update(|pane, window, cx| pane.undo(&gpui_base::input::Undo, window, cx));
    });
    fill(&mut stage);
}
