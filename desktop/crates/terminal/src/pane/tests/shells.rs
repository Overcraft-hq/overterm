//! What the shells' own scripts tell the pane, from real shells in empty homes.

use super::protocols::steps;
use super::*;
use ghostty_config::{ShellFeatures, ShellIntegration};
use ghostty_vt::{CommandStep, CursorShape, PromptKind};
use std::path::Path;

/// The shells there are here, with their file of settings for a login.
fn shells() -> Vec<(&'static str, &'static str)> {
    let known = [("/bin/zsh", ".zshrc"), ("/usr/bin/zsh", ".zshrc"), ("/bin/bash", ".profile")];
    known.into_iter().filter(|(shell, _)| Path::new(shell).is_file()).collect()
}

/// A prompt of this and nothing else, so that a line begins with what is
/// printed.
const PROMPT: &str = "PS1='$ '\n";

fn prompts(pane: &TerminalPane, count: usize) -> bool {
    pane.text().lines().filter(|line| line.starts_with('$')).count() >= count
}

/// Runs a line and gives what the app was told of it, up to the next prompt.
/// The shell is to be at one: what it said of that is not of this line.
fn told(
    pane: &Pane,
    line: &str,
    all: &Arc<Mutex<Vec<CommandStep>>>,
    cx: &mut VisualTestContext,
) -> Vec<CommandStep> {
    let waits = |all: &[CommandStep]| all.last() == Some(&CommandStep::Input);
    until(pane, cx, |_| waits(&all.lock().unwrap()));
    all.lock().unwrap().clear();
    run(pane, line, cx);
    until(pane, cx, |_| {
        let all = all.lock().unwrap();
        waits(&all) && all.iter().any(|step| matches!(step, CommandStep::End { .. }))
    });
    all.lock().unwrap().clone()
}

fn ended(steps: &[CommandStep]) -> Option<(i32, Duration)> {
    steps.iter().find_map(|step| match step {
        CommandStep::End { exit_code, ran } => Some(((*exit_code)?, (*ran)?)),
        _ => None,
    })
}

fn home(pane: &Pane, cx: &mut VisualTestContext) -> PathBuf {
    pane.update(cx, |pane, _| {
        let platform = pane._platform.as_ref().expect("a platform");
        platform.folders().path(overterm_platform::Folder::Home).to_owned()
    })
}

#[gpui::test]
fn a_shell_marks_its_prompts_and_commands(cx: &mut TestAppContext) {
    for (shell, file) in shells() {
        let settings = TerminalSettings::default();
        let (pane, cx) = open_shell_in(Some(shell), &[(file, PROMPT)], settings, cx);
        let (all, _watching) = steps(&pane, cx);
        until(&pane, cx, |pane| prompts(pane, 1));
        let one = told(&pane, "sleep 0.05; (exit 7)", &all, cx);
        let command = Some("sleep 0.05; (exit 7)".to_owned());
        assert_eq!(one[0], CommandStep::Output { command }, "{shell}");
        let (code, ran) = ended(&one).expect("an end");
        assert_eq!(code, 7, "{shell}");
        // Told by when its marks were read, which is a little after.
        assert!((Duration::from_millis(25)..Duration::from_secs(10)).contains(&ran), "{ran:?}");
        assert!(one.contains(&CommandStep::Prompt(PromptKind::Primary)), "{one:?}");
        // The shell's own idea of it is unchanged, and `$_` too.
        for line in ["sh -c 'exit 9'", "echo \"code $?\" last", "echo \"word $_\""] {
            told(&pane, line, &all, cx);
        }
        until(&pane, cx, |pane| pane.text().contains("\nword last"));
        assert!(pane.update(cx, |pane, _| pane.text()).contains("\ncode 9"), "{shell}");
        // What is odd in a command arrives as it was typed.
        let odd = "echo 'a;b%20c' \"ş\" # ?";
        let one = told(&pane, odd, &all, cx);
        let CommandStep::Output { command } = &one[0] else { panic!("{one:?}") };
        assert_eq!(command.as_deref(), Some(odd), "{shell}");
    }
}

#[gpui::test]
fn a_shell_says_its_folder_the_title_and_has_a_bar_at_the_prompt(cx: &mut TestAppContext) {
    for (shell, file) in shells() {
        let settings = TerminalSettings::default();
        let (pane, cx) = open_shell_in(Some(shell), &[(file, PROMPT)], settings, cx);
        let said = Arc::new(Mutex::new((PathBuf::new(), Vec::new())));
        let telling = Arc::clone(&said);
        let _watching = cx.update(|_, cx| {
            cx.subscribe(&pane, move |_, event, _| {
                let mut told = telling.lock().unwrap();
                match event {
                    PaneEvent::Said(Event::Directory(directory)) => {
                        assert!(directory.host.is_some());
                        told.0.clone_from(&directory.path);
                    }
                    PaneEvent::Title(title) => told.1.push(title.clone()),
                    _ => {}
                }
            })
        });
        until(&pane, cx, |pane| prompts(pane, 1));
        let cursor = |pane: &TerminalPane| {
            let cursor = pane.terminal.frame().cursor;
            (cursor.shape, cursor.blinking)
        };
        until(&pane, cx, |pane| cursor(pane) == (CursorShape::Bar, true));
        run(&pane, "mkdir 'a b%20;#ş?'; cd 'a b%20;#ş?'", cx);
        until(&pane, cx, |_| said.lock().unwrap().0.ends_with("a b%20;#ş?"));
        assert!(said.lock().unwrap().0.is_absolute());
        run(&pane, "cat", cx);
        until(&pane, cx, |pane| cursor(pane).0 == CursorShape::Block);
        until(&pane, cx, |_| said.lock().unwrap().1.last().is_some_and(|title| title == "cat"));
        pane.update(cx, |pane, cx| pane.press(Key::D, Modifiers::CONTROL, cx));
        until(&pane, cx, |_| {
            said.lock().unwrap().1.last().is_some_and(|title| title.ends_with("a b%20;#ş?"))
        });
        until(&pane, cx, |pane| cursor(pane).0 == CursorShape::Bar);
    }
}

#[gpui::test]
fn what_the_person_set_up_works_as_before(cx: &mut TestAppContext) {
    let zsh: &[(&str, &str)] = &[
        (".zshenv", "export ZDOTDIR=$HOME/there\n"),
        (
            "there/.zshrc",
            "setopt ksh_arrays sh_word_split noclobber nounset\n\
             alias print='echo wrong' typeset='echo wrong'\n\
             theme() { local code=$?; PS1=\"\\$ was $code \"; }\n\
             precmd_functions+=(theme)\n\
             preexec() { echo \"runs $1\"; }\n\
             RPROMPT=right\n",
        ),
        ("there/.zlogin", "LOGIN=read\n"),
    ];
    let bash: &[(&str, &str)] = &[
        (".bash_profile", ". ~/.bashrc; LOGIN=read\n"),
        (".profile", "LOGIN=wrong\n"),
        (
            ".bashrc",
            "set -u; set -o noclobber\n\
             PROMPT_COMMAND='code=$?; PS1=\"\\$ was $code \";'\n\
             trap 'echo runs it >&2' EXIT\n",
        ),
    ];
    for (shell, _) in shells() {
        let is_zsh = shell.ends_with("zsh");
        let files = if is_zsh { zsh } else { bash };
        let settings = TerminalSettings::default();
        let (pane, cx) = open_shell_in(Some(shell), files, settings, cx);
        let (all, _watching) = steps(&pane, cx);
        until(&pane, cx, |pane| prompts(pane, 1));
        let one = told(&pane, "sh -c 'exit 5'", &all, cx);
        assert_eq!(ended(&one).map(|(code, _)| code), Some(5), "{shell}: {one:?}");
        until(&pane, cx, |pane| pane.text().contains("\n$ was 5"));
        run(&pane, "echo \"login $LOGIN\"; env | grep -c OVERTERM_", cx);
        until(&pane, cx, |pane| pane.text().contains("\nlogin read\n0\n"));
        if is_zsh {
            run(&pane, "echo \"at ${ZDOTDIR#$HOME}\"", cx);
            until(&pane, cx, |pane| pane.text().contains("\nat /there"));
        }
        let text = pane.update(cx, |pane, _| pane.text());
        assert!(!text.contains("wrong") && !text.contains("not set"), "{shell}: {text}");
        assert!(!is_zsh || text.contains("runs sh -c"), "{text}");
        // Their files are as they wrote them.
        let home = home(&pane, cx);
        for (name, text) in files {
            assert_eq!(std::fs::read_to_string(home.join(name)).unwrap(), *text);
        }
    }
}

#[gpui::test]
fn a_shell_can_be_left_alone(cx: &mut TestAppContext) {
    for (shell, file) in shells() {
        for (integration, features) in [
            (ShellIntegration::None, ShellFeatures::default()),
            (ShellIntegration::Detect, ShellFeatures { cursor: false, title: false }),
        ] {
            let marks = integration != ShellIntegration::None;
            let settings = TerminalSettings {
                shell_integration: integration,
                shell_features: features,
                ..TerminalSettings::default()
            };
            let (pane, cx) = open_shell_in(Some(shell), &[(file, PROMPT)], settings, cx);
            let (all, _watching) = steps(&pane, cx);
            until(&pane, cx, |pane| prompts(pane, 1));
            run(&pane, "echo d''one", cx);
            until(&pane, cx, |pane| pane.text().contains("\ndone") && prompts(pane, 2));
            assert_eq!(!all.lock().unwrap().is_empty(), marks, "{shell}");
            let shape = pane.update(cx, |pane, _| pane.terminal.frame().cursor.shape);
            assert_eq!(shape, CursorShape::Block, "{shell}");
        }
    }
}

/// A program that asked for keys in Kitty's way and died leaves a shell that
/// would get them so.
#[gpui::test]
fn the_keyboard_is_the_shells_again_after_a_program_that_died(cx: &mut TestAppContext) {
    for (shell, file) in shells() {
        let settings = TerminalSettings::default();
        let (pane, cx) = open_shell_in(Some(shell), &[(file, PROMPT)], settings, cx);
        let (all, _watching) = steps(&pane, cx);
        until(&pane, cx, |pane| prompts(pane, 1));
        told(&pane, "printf '\\033[=31u'", &all, cx);
        run(&pane, "echo it w''orks", cx);
        until(&pane, cx, |pane| pane.text().contains("\nit works"));
    }
}

/// The cell a text on the screen begins at, the last of them.
fn find(pane: &TerminalPane, text: &str) -> Option<(u16, u16)> {
    let screen = pane.terminal.frame().text();
    let rows: Vec<&str> = screen.lines().collect();
    let row = rows.iter().rposition(|line| line.contains(text))?;
    let before = &rows[row][..rows[row].rfind(text)?];
    let wide = |char: char| if ('\u{1100}'..'\u{ffff}').contains(&char) { 2 } else { 1 };
    Some((before.chars().map(wide).sum(), row as u16))
}

/// Clicks some cells after a text's beginning, then types there: where the
/// shell has its cursor is seen from that.
fn click_and_type(pane: &Pane, on: &str, after: u16, typed: &str, cx: &mut VisualTestContext) {
    until(pane, cx, |pane| find(pane, on).is_some());
    let (col, row) = pane.update(cx, |pane, _| find(pane, on)).unwrap();
    let at = cell(pane, col + after, row, cx);
    cx.simulate_click(at, gpui::Modifiers::none());
    pane.update(cx, |pane, cx| pane.type_text(typed, cx));
}

#[gpui::test]
fn a_click_moves_the_cursor_in_a_real_shell(cx: &mut TestAppContext) {
    for (shell, _) in shells() {
        let zsh = shell.ends_with("zsh");
        // Two lines, and in zsh something at the right.
        let files: &[(&str, &str)] = if zsh {
            &[(".zshrc", "PS1=$'top\\n$ '; RPS1=right; ZLE_RPROMPT_INDENT=1\n")]
        } else {
            &[(".profile", "PS1='top\\n$ '\n")]
        };
        let (pane, cx) = open_shell_in(Some(shell), files, TerminalSettings::default(), cx);
        let bells = Arc::new(Mutex::new(0));
        let rung = Arc::clone(&bells);
        let _watching = cx.update(|_, cx| {
            cx.subscribe(&pane, move |_, event, _| {
                if matches!(event, PaneEvent::Said(Event::Bell)) {
                    *rung.lock().unwrap() += 1;
                }
            })
        });
        let shows = |text: &str, cx: &mut VisualTestContext| {
            until(&pane, cx, |pane| pane.text().contains(text));
        };
        until(&pane, cx, |pane| prompts(pane, 1));
        run(&pane, "echo o''ut", cx);
        until(&pane, cx, |pane| pane.text().contains("\nout") && prompts(pane, 2));
        pane.update(cx, |pane, cx| pane.type_text("echo abcdef", cx));
        click_and_type(&pane, "echo abcdef", 7, "1", cx);
        shows("$ echo ab1cdef", cx);
        // Forward, from there.
        click_and_type(&pane, "ab1cdef", 5, "2", cx);
        shows("$ echo ab1cd2ef", cx);
        // Past the end, then on the prompt's own line: the end, the beginning.
        click_and_type(&pane, "ab1cd2ef", 20, "3", cx);
        shows("$ echo ab1cd2ef3", cx);
        click_and_type(&pane, "$ echo ab1cd2ef3", 0, "\\", cx);
        shows("$ \\echo ab1cd2ef3", cx);
        // In what was printed before, and at the right: it stays.
        click_and_type(&pane, "out", 1, "e", cx);
        shows("$ \\eecho ab1cd2ef3", cx);
        if zsh {
            click_and_type(&pane, "right", 2, "e", cx);
            shows("$ \\eeecho ab1cd2ef3", cx);
        }
        pane.update(cx, |pane, cx| pane.press(Key::C, Modifiers::CONTROL, cx));
        until(&pane, cx, |pane| prompts(pane, 3));

        // Characters of two cells, on their right halves too.
        pane.update(cx, |pane, cx| pane.type_text("echo a日本語b", cx));
        click_and_type(&pane, "日本語b", 5, "4", cx);
        shows("$ echo a日本4語b", cx);
        click_and_type(&pane, "日本4語b", 0, "5", cx);
        shows("$ echo a5日本4語b", cx);
        pane.update(cx, |pane, cx| pane.press(Key::C, Modifiers::CONTROL, cx));
        until(&pane, cx, |pane| prompts(pane, 4));

        // Over the ends of rows, back and forth.
        let long = format!("echo {}middle{}", "x".repeat(150), "y".repeat(150));
        pane.update(cx, |pane, cx| pane.type_text(&long, cx));
        until(&pane, cx, |pane| pane.text().replace('\n', "").contains(&long));
        click_and_type(&pane, "$ echo x", 7, "6", cx);
        shows("$ echo 6x", cx);
        click_and_type(&pane, "middle", 3, "7", cx);
        shows("mid7dle", cx);
        assert_eq!(*bells.lock().unwrap(), 0, "{shell}");
    }
}
