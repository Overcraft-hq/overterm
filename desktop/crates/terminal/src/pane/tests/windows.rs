//! Panes with a real console on Windows: `cmd` and PowerShell, which every
//! Windows has.

use super::powershell::MODULES;
use super::*;

const PROMPT: &str = "function prompt { '> ' }\n";

/// What a program reads as its keys, from PowerShell itself: key, character
/// and modifiers of each press. Alt is 1, Shift 2 and Control 4: no two
/// PowerShells have one word for none of them.
const KEYS: &str = "'reading'; do { $k = [Console]::ReadKey($true); \
    '<{0} {1} {2}>' -f $k.Key, [int]$k.KeyChar, [int]$k.Modifiers } until ($k.KeyChar -eq 'q')";

/// With the keyboard, as `cmd` or the person's shell.
fn shell<'a>(name: Option<&str>, cx: &'a mut TestAppContext) -> (Shell, &'a mut VisualTestContext) {
    let files = [("profile.ps1", MODULES)];
    let (pane, cx) = open_shell_in(name, &files, TerminalSettings::default(), cx);
    cx.update(|window, cx| {
        window.focus(&pane.focus_handle(cx), cx);
        window.activate_window();
    });
    (pane, cx)
}

fn powershell(cx: &mut TestAppContext) -> (Shell, &mut VisualTestContext) {
    let (pane, cx) = shell(None, cx);
    run(&pane, PROMPT.trim_end(), cx);
    until(&pane, cx, |pane| pane.text().trim_end().ends_with("\n>"));
    (pane, cx)
}

#[gpui::test]
fn a_program_hears_the_keys_that_have_no_bytes(cx: &mut TestAppContext) {
    let (pane, cx) = powershell(cx);
    run(&pane, KEYS, cx);
    until(&pane, cx, |pane| pane.text().contains("\nreading"));
    cx.simulate_keystrokes("escape shift-enter ctrl-1 ctrl-space ctrl-left backspace alt-b");
    pane.update(cx, |pane, cx| pane.type_text("ğ日q", cx));
    until(&pane, cx, |pane| pane.text().contains("<Q 113 0>"));
    let text = pane.update(cx, |pane, _| pane.text());
    for key in [
        "<Escape 27 0>",
        "<Enter 13 2>",
        "<D1 0 4>",
        "<Spacebar 32 4>",
        "<LeftArrow 0 4>",
        "<Backspace 8 0>",
        "<B 98 1>",
        " 287 ",
        " 26085 ",
    ] {
        assert!(text.contains(key), "{key}: {text}");
    }
}

#[gpui::test]
fn ctrl_c_stops_what_runs_and_not_the_shell(cx: &mut TestAppContext) {
    let (pane, cx) = powershell(cx);
    run(&pane, "'be' + 'gun'; Start-Sleep 1000; 'never'", cx);
    until(&pane, cx, |pane| pane.text().contains("\nbegun"));
    cx.simulate_keystrokes("ctrl-c");
    // The console forgets what was typed before it.
    until(&pane, cx, |pane| pane.text().trim_end().ends_with("\n>"));
    run(&pane, "'af' + 'ter'", cx);
    until(&pane, cx, |pane| pane.text().contains("\nafter"));
    // And a program of its own, in cmd too.
    let (pane, cx) = shell(Some("cmd"), cx);
    run(&pane, "ping -n 1000 127.0.0.1", cx);
    until(&pane, cx, |pane| pane.text().contains("127.0.0.1:"));
    cx.simulate_keystrokes("ctrl-c");
    until(&pane, cx, |pane| pane.text().trim_end().ends_with("home>"));
    run(&pane, "set /a 40+2", cx);
    until(&pane, cx, |pane| pane.text().contains("42"));
}

#[gpui::test]
fn a_paste_has_one_return_for_a_lines_end(cx: &mut TestAppContext) {
    let (pane, cx) = shell(Some("cmd"), cx);
    run(&pane, "prompt $$$S& cls", cx);
    until(&pane, cx, |pane| pane.text().trim() == "$");
    cx.update(|window, cx| {
        pane.update(cx, |pane, cx| {
            pane.settings.paste_protection = false;
            pane.put("echo one\r\necho two\r\n", true, window, cx);
        });
    });
    until(&pane, cx, |pane| pane.text().contains("\ntwo"));
    let prompts = pane.update(cx, |pane, _| pane.text().matches("$ ").count());
    assert!(prompts <= 3, "no empty lines were entered");
}

#[gpui::test]
fn a_program_is_told_the_size(cx: &mut TestAppContext) {
    let (pane, cx) = powershell(cx);
    let size = "\"size $([Console]::WindowWidth) $([Console]::WindowHeight).\"";
    for width in [600., 900.] {
        cx.simulate_resize(gpui::size(px(width), px(400.)));
        cx.run_until_parked();
        cx.executor().advance_clock(RESIZE);
        until(&pane, cx, |pane| pane.wanted == pane.size && pane.resizing.is_none());
        run(&pane, size, cx);
        let grid = pane.update(cx, |pane, _| pane.grid());
        let said = format!("size {} {}.", grid.cols, grid.rows);
        until(&pane, cx, move |pane| pane.text().contains(&said));
    }
}
