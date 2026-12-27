//! A pane among others: behind another tab, with a key that may be the app's.

use super::*;

#[gpui::test]
fn a_pane_behind_another_tab_is_read_and_not_drawn(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    feed(&pane, "before\r\n", cx);
    cx.update(|window, cx| pane.update(cx, |pane, cx| pane.set_shown(false, window, cx)));
    cx.run_until_parked();
    let drawn = pane.update(cx, |pane, _| pane.stats().frames);
    feed(&pane, "\x1b]2;renamed\x07meanwhile\r\n", cx);
    feed(&pane, "more\r\n", cx);
    let (frames, title, text) = pane
        .update(cx, |pane, _| (pane.stats().frames, pane.title().to_owned(), pane.frame.text()));
    assert_eq!((frames, title.as_str()), (drawn, "renamed"), "heard, and never drawn");
    assert!(!text.contains("meanwhile"));
    cx.update(|window, cx| pane.update(cx, |pane, cx| pane.set_shown(true, window, cx)));
    cx.run_until_parked();
    assert!(pane.update(cx, |pane, _| pane.frame.text()).contains("meanwhile\nmore"));
    // Its window hidden, and shown again: it is behind the other tab still.
    cx.update(|window, cx| pane.update(cx, |pane, cx| pane.set_shown(false, window, cx)));
    let window = cx.window_handle();
    for visibility in [WindowVisibility::Hidden, WindowVisibility::Visible] {
        cx.cx.simulate_window_visibility_change(window, visibility);
        cx.run_until_parked();
    }
    feed(&pane, "again", cx);
    assert!(!pane.update(cx, |pane, _| pane.frame.text()).contains("again"));
}

/// Ghostty's keys for the tabs off a Mac go to the program where there is one
/// tab only.
#[gpui::test]
fn a_key_with_nothing_to_do_is_the_programs(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    let asked = Rc::new(std::cell::RefCell::new(Vec::new()));
    let told = asked.clone();
    let _watching = cx.update(|_, cx| {
        cx.subscribe(&pane, move |_, event, _| {
            if let PaneEvent::Asked(action) = event {
                told.borrow_mut().push(action.clone());
            }
        })
    });
    let there_are = Rc::new(std::cell::Cell::new(false));
    let can = there_are.clone();
    pane.update(cx, |pane, _| {
        pane.settings.keybinds = ghostty_config::Keybinds::of(&[
            "performable:ctrl+shift+arrow_right=next_tab",
            "ctrl+shift+t=new_tab",
        ]);
        pane.set_can(move |action, _| *action != Action::NextTab || can.get());
    });
    written(&pane, cx);
    cx.simulate_keystrokes("ctrl-shift-right");
    assert_eq!(written(&pane, cx), "\x1b[1;6C");
    assert!(asked.borrow().is_empty());
    there_are.set(true);
    cx.simulate_keystrokes("ctrl-shift-right ctrl-shift-t");
    assert_eq!(written(&pane, cx), "");
    assert_eq!(*asked.borrow(), [Action::NextTab, Action::NewTab]);
}

#[cfg(unix)]
#[gpui::test]
fn a_shell_that_runs_something_says_so(cx: &mut TestAppContext) {
    let (pane, cx) = open_shell_in(Some("/bin/sh"), &[], TerminalSettings::default(), cx);
    let runs = |pane: &TerminalPane| pane.runs_something()();
    // Its words come after the prompt when it was typed before there was one.
    run(&pane, "echo it ra''n", cx);
    until(&pane, cx, |pane| pane.text().contains("it ran") && !runs(pane));
    run(&pane, "sleep 100", cx);
    until(&pane, cx, runs);
    // The shell gives the terminal away a moment before what it started is that
    // program: a ^C just then is the shell's, and ends nothing.
    for _ in 0..60 {
        pane.update(cx, |pane, cx| pane.type_text("\x03", cx));
        let begun = std::time::Instant::now();
        while pane.update(cx, |pane, _| runs(pane)) && begun.elapsed() < Duration::from_secs(1) {
            cx.run_until_parked();
            std::thread::sleep(Duration::from_millis(10));
        }
        if !pane.update(cx, |pane, _| runs(pane)) {
            break;
        }
    }
    until(&pane, cx, |pane| !runs(pane));
    assert!(!open(&mut cx.cx.clone()).0.update(cx, |pane, _| runs(pane)), "no program at all");
}

/// What a program shows is what it shows, wherever the person looks.
#[gpui::test]
fn what_the_program_shows_while_one_looks_back(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    let lines: String = (0..200).map(|it| format!("line {it}\r\n")).collect();
    feed(&pane, &(lines + "\x1b[2J\x1b[Ha question\r\n\r\n  1. Yes"), cx);
    let shows = |cx: &mut VisualTestContext| pane.update(cx, |pane, _| pane.shows())();
    let (text, columns) = shows(cx);
    let wide = pane.update(cx, |pane, _| pane.grid().cols);
    assert_eq!((text.as_str(), columns), ("a question\n\n  1. Yes", usize::from(wide)));
    pane.update(cx, |pane, _| pane.terminal.with(|it| it.scroll(Scroll::Top)));
    feed(&pane, "\r\n  2. No", cx);
    assert!(pane.update(cx, |pane, _| pane.text()).starts_with("line 0"), "it was scrolled");
    assert_eq!(shows(cx).0, "a question\n\n  1. Yes\n  2. No");
    // A line that the terminal broke is one.
    feed(&pane, &format!("\x1b[2J\x1b[H{}", "a".repeat(usize::from(wide) + 5)), cx);
    assert_eq!(shows(cx).0, "a".repeat(usize::from(wide) + 5));
}
