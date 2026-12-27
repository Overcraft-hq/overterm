//! What the prompt of `cmd` tells the pane, from the one every Windows has.

use super::protocols::steps;
use super::told::*;
use super::*;
use ghostty_config::{ShellFeatures, ShellIntegration};
use ghostty_vt::{CommandStep, PromptKind};

fn open_cmd(
    settings: TerminalSettings,
    cx: &mut TestAppContext,
) -> (Shell, &mut VisualTestContext) {
    let (pane, cx) = open_shell_in(Some("cmd"), &[], settings, cx);
    until(&pane, cx, |pane| pane.text().trim_end().ends_with("home>"));
    (pane, cx)
}

fn is_at_prompt(pane: &TerminalPane) -> bool {
    pane.terminal.with(|terminal| terminal.is_at_prompt())
}

#[gpui::test]
fn cmd_marks_its_prompts_and_says_its_folder_and_the_title(cx: &mut TestAppContext) {
    let (pane, cx) = open_cmd(TerminalSettings::default(), cx);
    let (all, _watching) = steps(&pane, cx);
    let said = Arc::new(Mutex::new((PathBuf::new(), String::new())));
    let telling = Arc::clone(&said);
    let _watching_too = cx.update(|_, cx| {
        cx.subscribe(&pane, move |_, event, _| {
            let mut told = telling.lock().unwrap();
            match event {
                PaneEvent::Said(Event::Directory(directory)) => told.0.clone_from(&directory.path),
                PaneEvent::Title(title) => told.1.clone_from(title),
                _ => {}
            }
        })
    });
    until(&pane, cx, is_at_prompt);
    let name = "a b%20;#ş日";
    run(&pane, &format!("mkdir \"{name}\"& cd \"{name}\""), cx);
    until(&pane, cx, |_| {
        let said = said.lock().unwrap();
        said.0.ends_with(name) && said.1.ends_with(name)
    });
    let folder = said.lock().unwrap().0.clone();
    let expected = home(&pane, cx).join(name);
    assert_eq!(folder.canonicalize().unwrap(), expected.canonicalize().unwrap());
    until(&pane, cx, is_at_prompt);
    // What a command prints and asks is not at the prompt.
    all.lock().unwrap().clear();
    run(&pane, "echo one& set /p x=ask:", cx);
    until(&pane, cx, |pane| pane.text().trim_end().ends_with("\none\nask:"));
    assert!(!pane.update(cx, |pane, _| is_at_prompt(pane)));
    assert_eq!(*all.lock().unwrap(), []);
    run(&pane, "", cx);
    until(&pane, cx, |_| all.lock().unwrap().last() == Some(&CommandStep::Input));
    let all = all.lock().unwrap();
    assert!(all.contains(&CommandStep::Prompt(PromptKind::Primary)), "{all:?}");
}

/// A program that asked for keys in Kitty's way and died leaves a shell that
/// would get them so.
#[gpui::test]
fn the_keyboard_is_cmds_again_after_a_program_that_died(cx: &mut TestAppContext) {
    let (pane, cx) = open_cmd(TerminalSettings::default(), cx);
    let asks = "[Console]::Write([char]27 + '[=31uas' + 'ked')";
    run(&pane, &format!("powershell -NoProfile -Command \"{asks}\""), cx);
    until(&pane, cx, |pane| pane.text().contains("\nasked"));
    until(&pane, cx, |pane| pane.modes.kitty_keyboard == 0);
    run(&pane, "set /a 40+2", cx);
    until(&pane, cx, |pane| pane.text().contains("\n42"));
}

#[gpui::test]
fn a_click_moves_the_cursor_in_cmd(cx: &mut TestAppContext) {
    let (pane, cx) = open_cmd(TerminalSettings::default(), cx);
    // A short prompt, for the line to be on one row.
    run(&pane, "cd \\", cx);
    until(&pane, cx, |pane| pane.text().trim_end().ends_with(":\\>") && is_at_prompt(pane));
    pane.update(cx, |pane, cx| pane.type_text("echo abcdef", cx));
    // The text is there a moment before the cursor is back in its place.
    let at = |line: &str, after: u16, cx: &mut VisualTestContext| {
        until(&pane, cx, |pane| {
            let cursor = pane.terminal.frame().cursor.at;
            find(pane, line).is_some_and(|(col, row)| cursor == Some((col + after, row)))
        });
    };
    at(">echo abcdef", 12, cx);
    click_and_type(&pane, "echo abcdef", 7, "1", cx);
    at(">echo ab1cdef", 9, cx);
    click_and_type(&pane, "ab1cdef", 5, "2", cx);
    at(">echo ab1cd2ef", 12, cx);
    click_and_type(&pane, "ab1cd2ef", 20, "3", cx);
    at(">echo ab1cd2ef3", 15, cx);
}

#[gpui::test]
fn cmd_can_be_left_alone(cx: &mut TestAppContext) {
    let settings = TerminalSettings {
        shell_integration: ShellIntegration::None,
        shell_features: ShellFeatures::default(),
        ..TerminalSettings::default()
    };
    let (pane, cx) = open_cmd(settings, cx);
    let (all, _watching) = steps(&pane, cx);
    run(&pane, "set /a 40+2", cx);
    until(&pane, cx, |pane| pane.text().contains("\n42"));
    until(&pane, cx, |pane| pane.text().trim_end().ends_with("home>"));
    assert_eq!(*all.lock().unwrap(), []);
}
