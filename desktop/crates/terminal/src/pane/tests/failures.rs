//! From one command that failed to the next.

use super::*;

/// What a shell with integration prints of a command, and the prompt after it.
fn runs(name: &str, lines: usize, exit: i32) -> String {
    let printed = format!("{name} says\r\n").repeat(lines);
    format!("{name}\r\n\x1b]133;C\x07{printed}\x1b]133;D;{exit}\x07{PROMPT}")
}

const PROMPT: &str = "\x1b]133;A\x07$ \x1b]133;B\x07";

/// The first line that is seen.
fn top(pane: &Pane, cx: &mut VisualTestContext) -> String {
    pane.update(cx, |pane, _| pane.frame.rows[0].content.text().trim_end().to_owned())
}

fn goes(pane: &Pane, around: bool, cx: &mut VisualTestContext) -> Option<String> {
    let went = pane.update(cx, |pane, cx| pane.go_to_failure(around, cx));
    cx.run_until_parked();
    went.then(|| top(pane, cx))
}

#[gpui::test]
fn from_one_failure_to_the_next(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    feed(&pane, PROMPT, cx);
    assert!(!pane.read_with(cx, |it, _| it.has_failures()));
    feed(&pane, &runs("lint", 60, 1), cx);
    feed(&pane, &runs("build", 60, 0), cx);
    feed(&pane, &runs("test", 60, 101), cx);
    feed(&pane, &runs("done", 60, 0), cx);
    // Below there is none; round it goes to the oldest, then on.
    assert_eq!(goes(&pane, false, cx), None);
    assert_eq!(goes(&pane, true, cx).as_deref(), Some("$ lint"));
    assert_eq!(goes(&pane, false, cx).as_deref(), Some("$ test"));
    assert_eq!(goes(&pane, false, cx), None);
    assert_eq!(goes(&pane, true, cx).as_deref(), Some("$ lint"));
    // Lines that came since have moved none of them.
    feed(&pane, &runs("more", 90, 0), cx);
    assert_eq!(goes(&pane, false, cx).as_deref(), Some("$ test"));
    // What runs has the screen for itself.
    feed(&pane, "top\r\n\x1b]133;C\x07", cx);
    assert_eq!(
        (pane.read_with(cx, |it, _| it.has_failures()), goes(&pane, true, cx)),
        (false, None)
    );
    feed(&pane, &format!("\x1b]133;D;0\x07{PROMPT}"), cx);
    // Return on an empty line ends with the code of the one before.
    feed(&pane, &runs("oops", 1, 127), cx);
    let count = |cx: &mut VisualTestContext| pane.read_with(cx, |it, _| it.failures.failed.len());
    assert_eq!(count(cx), 3);
    feed(&pane, &format!("\r\n\x1b]133;D;127\x07{PROMPT}"), cx);
    assert_eq!(count(cx), 3);
}

/// Other text is in its place then.
#[gpui::test]
fn what_is_cleared_is_forgotten(cx: &mut TestAppContext) {
    // `clear`, the same without its last word, and what a shell does at ⌃L.
    for clears in ["\x1b[H\x1b[2J\x1b[3J", "\x1b[H\x1b[2J", "\x1b[H\x1b[J", "\x1bc"] {
        let (pane, cx) = open(cx);
        feed(&pane, PROMPT, cx);
        feed(&pane, &runs("lint", 3, 1), cx);
        feed(&pane, &format!("clear\r\n\x1b]133;C\x07{clears}\x1b]133;D;0\x07{PROMPT}"), cx);
        feed(&pane, &runs("build", 90, 0), cx);
        // It is where it was, or nowhere.
        let at = goes(&pane, true, cx);
        assert!(at.is_none() || at.as_deref() == Some("$ lint"), "{clears:?}: {at:?}");
    }
    // By the key for it, with what failed far above.
    let (pane, cx) = open(cx);
    feed(&pane, PROMPT, cx);
    feed(&pane, &runs("lint", 90, 1), cx);
    feed(&pane, &runs("build", 90, 0), cx);
    cx.update(|window, cx| {
        pane.update(cx, |pane, cx| pane.clear(window, cx));
    });
    feed(&pane, &runs("build", 90, 0), cx);
    assert_eq!(goes(&pane, true, cx), None);
}
