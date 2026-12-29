//! How long the interface is held, with a text as large as they get. Run by
//! hand, in release (docs/rust.md, The editor):
//!
//! `OVERTERM_MEASURE=<file> cargo test --release -p overterm-editor -- \
//!  --ignored --nocapture --test-threads=1 measure`

use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui::Focusable as _;
use overterm_lsp::{OpenText, Status};
use overterm_text::{Cancel, Document, Fingerprint, Query, Rope, position};
use overterm_vim::{Fold, Key};

use super::navigating::Checkout;
use super::pictures::Stage;
use super::serving::Bench;
use crate::pane::Read;
use crate::replacing::Made;
use crate::{EditorPane, Look, Options, VimMemory, keys};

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

/// A file of its own with what is in the one to be measured with.
fn opened(options: Options) -> (Stage, tempfile::TempDir) {
    let path = PathBuf::from(std::env::var_os("OVERTERM_MEASURE").expect("OVERTERM_MEASURE"));
    println!("{}", path.display());
    // Never the file itself.
    let copy = tempfile::tempdir().unwrap();
    let file = copy.path().join(path.file_name().unwrap());
    std::fs::copy(&path, &file).unwrap();
    let mut stage = Stage::new((1200., 800.), |window, cx| {
        EditorPane::with_text("", options, Look::default(), window, cx)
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
    (stage, copy)
}

/// A note as long as Live Preview is drawn for, with something in every line.
#[test]
#[ignore = "run by hand"]
fn measure_live() {
    let part = "## A heading\nSome **bold** words, `code` and [[A note|a link]] #tag\n- [ ] a task\n> said\n\n";
    let note = part.repeat((crate::filling::PIECE - 1000) / part.len());
    let markdown = overterm_syntax::Language::named("markdown");
    for is_live in [false, true] {
        println!("live: {is_live}, {} bytes", note.len());
        let options = Options { language: markdown, ..Options::default() };
        let mut stage = Stage::new((1200., 800.), |window, cx| {
            let mut pane = EditorPane::with_text(&*note, options, Look::default(), window, cx);
            pane.set_live_preview(is_live, window, cx);
            pane
        })
        .expect("a renderer");
        fill(&mut stage);
        Times::of(50, || {
            stage.update(|pane, window, cx| pane.type_text(None, "x", window, cx));
            stage.frame_only();
        })
        .say("a key and its frame");
        let mut at = 0;
        Times::of(50, || {
            at += part.len();
            stage.update(|pane, _, cx| pane.select(&[at..at], cx));
            stage.frame_only();
        })
        .say("the caret on another line, and its frame");
    }
}

#[test]
#[ignore = "run by hand, with a large file"]
fn measure() {
    let (mut stage, _file) = opened(Options::default());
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
    by_wheel(&mut stage, 4_000.0, "scrolled five screens at once, a frame");
    by_wheel(&mut stage, 60.0, "scrolled three lines, a frame");
    stage.update(|pane, _, _| pane.point_beside());
    by_wheel(&mut stage, 60.0, "  the pointer beside the text");
    stage.update(|pane, _, cx| pane.pointer_is_at(None, cx));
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
    by_wheel(&mut stage, 60.0, "scrolled three lines, the bar open");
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
    folded(&mut stage);
    marked(&mut stage);
    in_conflict(&mut stage);
    replace_all(&mut stage);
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

/// From the text's top, each step as far.
fn by_wheel(stage: &mut Stage, step: f64, what: &str) {
    let mut at = 0.0;
    let mut scroll = |stage: &mut Stage| {
        stage.update(|pane, _, cx| {
            // As the wheel has it: else what was gone to last is gone to again.
            pane.aim_ends();
            pane.view.update(cx, |view, cx| view.set_scroll_y_f64(-at, cx));
        });
        at += step;
    };
    scroll(stage);
    stage.settle();
    Times::of(200, || {
        scroll(stage);
        stage.frame_only();
    })
    .say(what);
}

/// Everything that can be, and the arrows beside the lines.
fn folded(stage: &mut Stage) {
    let mut fold = |what, name: &str| {
        once(name, || {
            if let Err(why) = stage.update(|pane, window, cx| pane.fold(what, window, cx)) {
                println!("  {why}");
            }
            stage.frame_only();
        });
    };
    fold(Fold::CloseAll, "all folded, and its frame");
    fold(Fold::OpenAll, "and opened");
    stage.update(|pane, _, _| pane.point_beside());
    let seen = stage.update(|pane, _, cx| pane.seen(cx)).unwrap();
    Times::of(200, || {
        stage.update(|pane, _, _| pane.look_for_arrows(&seen));
    })
    .say("  which of the lines have an arrow");
    stage.update(|pane, _, cx| pane.pointer_is_at(None, cx));
}

const CONFLICT: &str = "<<<<<<< HEAD\nlet a = 1;\n=======\nlet a = 2;\n>>>>>>> other\n";

/// A thousand conflicts more, and the caret in one of them.
fn in_conflict(stage: &mut Stage) {
    let rest = stage.update(|pane, _, _| pane.text().len());
    let begun = Instant::now();
    stage.update(|pane, window, cx| {
        pane.select(&[0..0], cx);
        pane.put(&CONFLICT.repeat(1_000), window, cx);
    });
    while stage.update(|pane, _, _| pane.merging.conflicts.is_empty()) {
        assert!(begun.elapsed() < Duration::from_secs(20));
        stage.cx.run_until_parked();
    }
    println!("  1,000 conflicts put in and read {:14.0} ms", begun.elapsed().as_secs_f64() * 1e3);
    let read = stage.update(|pane, _, cx| {
        // Not where a mark ends: that is read again.
        let at = pane.text().to_string().find("let a").unwrap() + 1;
        pane.select(&[at..at], cx);
        pane.merging.read
    });
    stage.settle();
    Times::of(100, || {
        stage.update(|pane, window, cx| pane.type_text(None, "x", window, cx));
        stage.frame_only();
    })
    .say("a key and its frame, in a conflict");
    assert_eq!(stage.update(|pane, _, _| pane.merging.read), read);
    Times::of(20, || {
        stage.update(|pane, window, cx| pane.accept_ours(&keys::AcceptOurs, window, cx));
        stage.frame_only();
    })
    .say("a side taken, and its frame");
    stage.update(|pane, window, cx| {
        let put = 0..pane.text().len() - rest;
        pane.select(&[put], cx);
        pane.put("", window, cx);
    });
    stage.settle();
}

/// The marks beside the lines, with a change every hundred lines.
fn marked(stage: &mut Stage) {
    let text = stage.update(|pane, _, _| pane.text().clone());
    let mut before = text.to_string();
    for line in (0..position::lines(&text)).rev().step_by(100) {
        before.insert(position::line_start(&text, line), '-');
    }
    let old = Rope::from_str(&before);
    let before = Fingerprint::of(&old);
    let changed = once("compared with the last commit, beside", || {
        before.changed_in(&Fingerprint::of(&text), &Cancel::default()).unwrap()
    });
    println!("  {}", changed.len());
    stage.update(|pane, _, cx| pane.compare_with(before, cx));
    while !stage.update(|pane, _, _| pane.marks.is_settled()) {
        stage.settle();
    }
    Times::of(50, || {
        stage.update(|pane, window, cx| pane.type_text(None, "z", window, cx));
        stage.frame_only();
    })
    .say("a key and its frame, the lines marked");
    stage.update(|pane, _, cx| pane.open_with(0, old, cx));
    stage.settle();
    println!(
        "  {:?}",
        stage.update(|pane, _, _| pane.marks.opened.as_ref().map(|one| one.said().1))
    );
    Times::of(50, || {
        stage.update(|pane, window, cx| pane.type_text(None, "z", window, cx));
        stage.frame_only();
    })
    .say("a key and its frame, a change's old lines shown");
    stage.update(|pane, _, cx| pane.close_change(cx));
}

/// Every `e` by the find bar: what is done beside the interface, and what that
/// waits for.
fn replace_all(stage: &mut Stage) {
    let (text, version) = stage.update(|pane, window, cx| {
        pane.close_find(window, cx);
        pane.select(&[0..0], cx);
        pane.replaced_with = "E".to_owned();
        pane.replace(&keys::Replace, window, cx);
        pane.toggle(|query| &mut query.match_case, cx);
        pane.look_for("e", window, cx);
        (pane.text().clone(), pane.document.buffer().version())
    });
    stage.settle();
    println!("  {}", stage.update(|pane, _, _| pane.search.as_ref().unwrap().count()));
    let query = Query { text: "e".to_owned(), match_case: true, ..Default::default() };
    let made = once("every e replaced, beside the interface", || {
        Made::of(&query, &text, &[0..text.len()], "E", &Cancel::default())
    });
    once("  given to the text", || {
        stage.update(|pane, window, cx| pane.made(version, made, window, cx));
    });
    println!("  {}", stage.update(|pane, _, _| pane.said.clone()).unwrap_or_default());
    fill(stage);
    once("and undone", || {
        stage.update(|pane, window, cx| pane.undo(&gpui_base::input::Undo, window, cx));
    });
    fill(stage);
    stage.update(|pane, window, cx| pane.close_find(window, cx));
    stage.settle();
}

/// A key from the system on, whatever hears of it.
fn press(key: &'static str, stage: &mut Stage) {
    let key = gpui::Keystroke::parse(key).unwrap().with_simulated_ime();
    let pressed = |_, window: &mut gpui::Window, cx: &mut gpui::App| {
        window.dispatch_keystroke(key, cx);
    };
    stage.cx.update_window(stage.window, pressed).unwrap();
    // The clock of these tests may say that one beside the interface is late
    // when it isn't.
    while stage.update(|pane, _, _| pane.is_beside()) {
        stage.cx.run_until_parked();
    }
}

/// The same keys without Vim and with it, and Vim's own.
#[test]
#[ignore = "run by hand, with a large file"]
fn measure_keys() {
    for vim in [None, Some(VimMemory::default())] {
        let is_vim = vim.is_some();
        let (mut stage, _file) = opened(Options { vim, ..Options::default() });
        println!("{}", if is_vim { "WITH VIM" } else { "WITHOUT VIM" });
        let middle = stage.update(|pane, _, cx| {
            let middle = position::line_start(pane.text(), position::lines(pane.text()) / 2);
            pane.select(&[middle..middle], cx);
            middle
        });
        stage.settle();
        if is_vim {
            press("i", &mut stage);
        }
        Times::of(100, || press("x", &mut stage)).say("a letter typed");
        Times::of(100, || {
            press("x", &mut stage);
            stage.frame_only();
        })
        .say("a letter typed and its frame");
        Times::of(100, || {
            press("right", &mut stage);
            stage.frame_only();
        })
        .say("an arrow and its frame");
        if !is_vim {
            continue;
        }
        press("escape", &mut stage);
        stage.update(|pane, _, cx| pane.select(&[middle..middle], cx));
        stage.settle();
        for keys in ["j", "k", "w", "x", "d d", "u", ".", "ctrl-e", "ctrl-d", "ctrl-u", "z z"] {
            Times::of(50, || {
                keys.split(' ').for_each(|key| press(key, &mut stage));
                stage.frame_only();
            })
            .say(&format!("  {keys} and its frame"));
        }
        // Those that may read all of it: what is done beside the interface,
        // and what is left for it.
        for line in ["G", "gg", "/nowhere to be found\n", ":%s/e/E/g\n", "u"] {
            let mut keys = Key::typed(line);
            let last = keys.pop().unwrap();
            for key in keys {
                let text = key.to_string();
                stage.update(|pane, window, cx| pane.type_text(None, &text, window, cx));
            }
            let job = stage.update(|pane, _, cx| pane.job(last, cx));
            let pressed = once(&format!("  {line:?}, beside the interface"), job).unwrap();
            once("    and in it", || {
                stage.update(|pane, window, cx| pane.take_over(pressed, window, cx));
            });
            once("    its frame", || stage.frame_only());
            fill(&mut stage);
        }
    }
}

/// The same keys without a language server and with one that says something
/// of each change, and with a list of completions there.
#[test]
#[ignore = "run by hand, with a large file"]
fn measure_servers() {
    let items = |count: usize| {
        let item = |index: usize| overterm_lsp::Completion {
            label: format!("some_name_{index}_of_thousands"),
            sort_text: Some(format!("{index:05}")),
            detail: Some("fn(&self, usize) -> Option<usize>".into()),
            ..overterm_lsp::Completion::default()
        };
        (0..count).map(item).collect::<Vec<_>>()
    };
    let bench = Bench::new(&[]);
    bench.serve("rust", &["quick"]);
    for (what, servers) in [("WITHOUT", None), ("WITH", bench.options().servers)] {
        let has = servers.is_some();
        let (mut stage, _file) = opened(Options { servers, ..Options::default() });
        stage.update(|pane, _, cx| {
            let middle = position::line_start(pane.text(), position::lines(pane.text()) / 2);
            pane.select(&[middle..middle], cx);
            pane.serve(cx);
        });
        stage.settle();
        let status = |pane: &EditorPane| pane.service.server.as_ref().map(OpenText::status);
        while has && stage.update(|pane, _, _| status(pane)) != Some(Status::Running) {
            stage.cx.run_until_parked();
        }
        println!("{what} A SERVER");
        // Commas: no word, so no list.
        Times::of(100, || press(",", &mut stage)).say("a key");
        Times::of(100, || {
            press(",", &mut stage);
            stage.frame_only();
        })
        .say("a key and its frame");
        for count in [100, 1_500, 10_000] {
            press("space", &mut stage);
            press("s", &mut stage);
            press("o", &mut stage);
            stage.update(|pane, _, cx| pane.offer(items(count), cx));
            stage.frame_only();
            let letters = ["m", "e", "_", "n", "a", "m", "e", "_"].into_iter().cycle();
            let mut letters = letters.take(8 * 8);
            Times::of(8, || {
                press(letters.next().unwrap(), &mut stage);
                stage.frame_only();
            })
            .say(&format!("a letter with {count} completions, a frame"));
            assert!(stage.update(|pane, _, cx| pane.completes(cx)));
        }
    }
}

/// The same keys without the line over the text and with it, and what it does
/// when the caret rests.
#[test]
#[ignore = "run by hand, with a large file"]
fn measure_breadcrumb() {
    for breadcrumb in [false, true] {
        let (mut stage, _file) = opened(Options { breadcrumb, ..Options::default() });
        println!("{} A BREADCRUMB", if breadcrumb { "WITH" } else { "WITHOUT" });
        stage.update(|pane, _, cx| {
            let middle = position::line_start(pane.text(), position::lines(pane.text()) / 2);
            pane.select(&[middle..middle], cx);
        });
        stage.settle();
        let is_known = |pane: &EditorPane| pane.breadcrumb.count() > 0;
        while breadcrumb && !stage.update(|pane, _, _| is_known(pane)) {
            stage.cx.background_executor().advance_clock(Duration::from_millis(100));
            stage.cx.run_until_parked();
        }
        println!("{} symbols", stage.update(|pane, _, _| pane.breadcrumb.count()));
        Times::of(100, || {
            press("right", &mut stage);
            stage.frame_only();
        })
        .say("an arrow and its frame");
        Times::of(100, || {
            stage.update(|pane, _, cx| pane.look_around_caret(cx));
        })
        .say("the caret rests");
        once("a letter, and the caret rests", || {
            press("x", &mut stage);
            stage.update(|pane, _, cx| pane.look_around_caret(cx));
        });
        Times::of(100, || {
            press("x", &mut stage);
            stage.frame_only();
        })
        .say("a letter typed and its frame");
    }
}

/// The same file in a checkout, for what only one has: git's marks, who last
/// changed the line, and conflicts.
#[test]
#[ignore = "run by hand, with a large file"]
fn measure_checkout() {
    let path = PathBuf::from(std::env::var_os("OVERTERM_MEASURE").expect("OVERTERM_MEASURE"));
    let text = std::fs::read_to_string(&path).unwrap();
    let checkout = Checkout::new().expect("git");
    let file = checkout.file("big.rs");
    std::fs::write(&file, &text).unwrap();
    checkout.git(&["add", "big.rs"]).unwrap();
    checkout.git(&["commit", "--quiet", "--message", "one"]).unwrap();
    for (what, options, conflicts) in [
        ("WITHOUT GIT", Options::default(), 0),
        ("WITH GIT", checkout.options(), 0),
        ("WITH GIT AND 1,000 CONFLICTS", checkout.options(), 1_000),
    ] {
        println!("{what}");
        std::fs::write(&file, CONFLICT.repeat(conflicts) + &text).unwrap();
        let (path, platform, has_git) = (file.clone(), &checkout.platform, options.files.is_some());
        let mut stage = Stage::new((1200., 800.), |window, cx| {
            EditorPane::open(path, platform, options, Look::default(), window, cx)
        })
        .expect("a renderer");
        let begun = Instant::now();
        while stage
            .update(|pane, _, _| pane.is_reading() || pane.merging.conflicts.len() < conflicts)
        {
            assert!(begun.elapsed() < Duration::from_secs(20), "it was never read");
            stage.settle();
        }
        fill(&mut stage);
        let middle = (CONFLICT.len() * conflicts + text.len()) / 2;
        let at = if conflicts > 0 { CONFLICT.find("let").unwrap() } else { middle };
        for (place, at) in [("in one, or in the middle", at), ("in the middle", middle)] {
            println!("{place}");
            stage.update(|pane, _, cx| pane.select(&[at..at], cx));
            let begun = Instant::now();
            while has_git && stage.update(|pane, _, cx| pane.who(0, cx).is_none()) {
                assert!(begun.elapsed() < Duration::from_secs(60), "git never answered");
                stage.cx.advance_clock(Duration::from_secs(1));
                stage.settle();
            }
            stage.settle();
            println!("  {:?}", stage.update(|pane, _, cx| pane.who(0, cx).map(|who| who.0)));
            Times::of(100, || {
                stage.update(|pane, window, cx| pane.type_text(None, "x", window, cx));
                stage.frame_only();
            })
            .say("  a key and its frame");
            Times::of(100, || {
                stage
                    .cx
                    .update_window(stage.window, |_, window, cx| {
                        window.dispatch_action(Box::new(gpui_base::input::MoveDown), cx);
                    })
                    .unwrap();
                stage.frame_only();
            })
            .say("  an arrow and its frame");
            stage.settle();
        }
    }
}
