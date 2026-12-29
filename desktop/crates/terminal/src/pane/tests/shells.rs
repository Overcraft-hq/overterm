//! What the shells' own scripts tell the pane, from real shells in empty homes.

use super::told::*;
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

#[gpui::test]
fn a_shell_marks_its_prompts_and_commands(cx: &mut TestAppContext) {
    for (shell, file) in shells() {
        let settings = TerminalSettings::default();
        let (pane, cx) = open_shell_in(Some(shell), &[(file, PROMPT)], settings, cx);
        let all = pane.steps();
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
        // A long one is cut, wherever that comes, and is a command all the same.
        for (more, part) in [(0, "ş "), (1, "ş "), (2, "ş "), (0, "it "), (1, "it ")] {
            let long = format!("true {}{}", "x".repeat(more), part.repeat(1_500));
            let one = told(&pane, long.trim_end(), &all, cx);
            let CommandStep::Output { command: Some(command) } = &one[0] else {
                panic!("{shell}: {one:?}")
            };
            let command = command.trim_end_matches('\u{fffd}');
            assert!(command.len() > 700 && long.starts_with(command), "{shell}: {command}");
            assert_eq!(ended(&one).expect("an end").0, 0, "{shell}");
        }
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

/// Git's bash on Windows and its like, for which a stand-in answers here: they
/// know their folders by other names than everybody else.
#[gpui::test]
fn a_bash_with_names_of_its_own_for_folders_is_asked_for_the_usual_ones(cx: &mut TestAppContext) {
    let shells = shells();
    let Some((shell, file)) = shells.iter().find(|(shell, _)| shell.ends_with("bash")) else {
        return;
    };
    let profile = format!("{PROMPT}OSTYPE=cygwin\nPATH=$HOME:$PATH\nchmod +x ~/cygpath\n");
    let cygpath = "#!/bin/sh\necho \"$2\" >>~/asked\n\
                   case $2 in */none) exit 1 ;; */far) echo //box/share/d ;; *) echo \"C:/x y/${2##*/}\" ;; esac\n";
    let files = [(*file, &*profile), ("cygpath", cygpath)];
    let (pane, cx) = open_shell_in(Some(shell), &files, TerminalSettings::default(), cx);
    let folder = Arc::new(Mutex::new(PathBuf::new()));
    let telling = Arc::clone(&folder);
    let _watching = cx.update(|_, cx| {
        cx.subscribe(&pane, move |_, event, _| {
            if let PaneEvent::Said(Event::Directory(directory)) = event {
                assert!(directory.host.is_some());
                telling.lock().unwrap().clone_from(&directory.path);
            }
        })
    });
    let all = pane.steps();
    until(&pane, cx, |pane| prompts(pane, 1));
    let is = |path: &str| folder.lock().unwrap().as_path() == Path::new(path);
    told(&pane, "mkdir a far none; cd a", &all, cx);
    until(&pane, cx, |_| is("C:/x y/a"));
    told(&pane, "true", &all, cx);
    told(&pane, "cd ../far", &all, cx);
    until(&pane, cx, |_| is("//box/share/d"));
    // No answer: nothing is told.
    told(&pane, "cd ../none", &all, cx);
    assert!(is("//box/share/d"));
    let asked = std::fs::read_to_string(home(&pane, cx).join("asked")).unwrap();
    let asked: Vec<_> = asked.lines().filter_map(|path| path.rsplit('/').next()).collect();
    assert_eq!(asked[1..], ["a", "far", "none"], "once a folder");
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
        let all = pane.steps();
        until(&pane, cx, |pane| prompts(pane, 1));
        let one = told(&pane, "sh -c 'exit 5'", &all, cx);
        assert_eq!(ended(&one).map(|(code, _)| code), Some(5), "{shell}: {one:?}");
        until(&pane, cx, |pane| pane.text().contains("\n$ was 5"));
        run(&pane, "echo \"login $LOGIN\"; env | grep -c OVERTERM_", cx);
        // macOS's bash says between the two, now and then, that it could not give
        // a program a group of its own ("child setpgid").
        until(&pane, cx, |pane| {
            let text = pane.text();
            text.contains("\nlogin read\n") && text.contains("\n0\n")
        });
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
            let all = pane.steps();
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
        let all = pane.steps();
        until(&pane, cx, |pane| prompts(pane, 1));
        told(&pane, "printf '\\033[=31u'", &all, cx);
        run(&pane, "echo it w''orks", cx);
        until(&pane, cx, |pane| pane.text().contains("\nit works"));
    }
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

/// What the app types is one line, and an agent's is a long one. While a shell reads its
/// files the terminal keeps no more than 1,024 bytes of one on macOS.
#[gpui::test]
fn a_line_of_any_length_arrives_once_the_shell_waits_for_one(cx: &mut TestAppContext) {
    // oh-my-zsh's two, which look at a paste letter by letter.
    let magic = "autoload -Uz bracketed-paste-magic url-quote-magic\n\
                 zle -N bracketed-paste bracketed-paste-magic\n\
                 zle -N self-insert url-quote-magic\n";
    let slow = "echo reads; while [ ! -e ~/go ]; do sleep 0.02; done\n";
    for (shell, file) in shells() {
        let is_zsh = shell.ends_with("zsh");
        for more in ["", magic].into_iter().take(if is_zsh { 2 } else { 1 }) {
            let settings = format!("{PROMPT}{slow}{more}");
            let files = [(file, &*settings)];
            let (pane, cx) = open_shell_in(Some(shell), &files, TerminalSettings::default(), cx);
            let waits = |pane: &TerminalPane| pane.waits_for_a_line()();
            until(&pane, cx, |pane| pane.text().contains("reads"));
            assert!(!pane.update(cx, |pane, _| waits(pane)), "{shell} reads its files");
            std::fs::write(home(&pane, cx).join("go"), "").unwrap();
            for count in [200, 450] {
                until(&pane, cx, waits);
                let rules = (0..count).map(|at| format!("Bash(* apply {at}*)"));
                let rules: Vec<_> = rules.collect();
                let words: String = rules.iter().map(|it| format!(" '{it}'")).collect();
                assert!(words.len() > count * 20, "{}", words.len());
                let before = pane.update(cx, |pane, _| pane.typed_into());
                pane.update(cx, |pane, cx| {
                    pane.paste_text(&format!("printf '%s|'{words} > ~/{count}; sleep 0.3"), cx);
                    pane.press(Key::Enter, Modifiers::NONE, cx);
                });
                assert_ne!(pane.update(cx, |pane, _| pane.typed_into()), before);
                let file = home(&pane, cx).join(count.to_string());
                until(&pane, cx, |_| std::fs::read(&file).is_ok_and(|it| it.ends_with(b"|")));
                assert!(!pane.update(cx, |pane, _| waits(pane)), "{shell} runs something");
                let came = std::fs::read_to_string(&file).unwrap();
                assert_eq!(came, rules.join("|") + "|", "{shell}");
            }
        }
    }
}

/// It reads its files until `go` is there, and what was typed only once `on` is.
const HELD: &str = "zmodload zsh/zselect\n\
                    held() { while [[ ! -e ~/$1 ]]; do zselect -t 2; done }\n\
                    zle-line-init() { held on }\nzle -N zle-line-init\n\
                    echo reads; held go\n";

/// What is put in then is the shell's alone.
#[gpui::test]
fn a_real_shell_is_free_at_its_empty_prompt_and_only_there(cx: &mut TestAppContext) {
    for (shell, _) in shells() {
        let files: &[(&str, &str)] = if shell.ends_with("zsh") {
            &[(".zshrc", "PS1=$'top\\n$ '; RPS1=right\n")]
        } else {
            &[(".profile", "PS1='top\\n$ '\n")]
        };
        let (pane, cx) = open_shell_in(Some(shell), files, TerminalSettings::default(), cx);
        let free = |pane: &TerminalPane| (pane.is_free(), pane.is_shells()());
        until(&pane, cx, |pane| prompts(pane, 1));
        until(&pane, cx, |pane| free(pane) == (true, true));
        pane.update(cx, |pane, cx| pane.type_text("ls", cx));
        until(&pane, cx, |pane| free(pane) == (false, true));
        // Taken back with the shell's own key.
        pane.update(cx, |pane, cx| pane.press(Key::U, Modifiers::CONTROL, cx));
        until(&pane, cx, |pane| free(pane) == (true, true));
        // It asks, as an agent or `rm -i` would.
        run(&pane, "cat", cx);
        until(&pane, cx, |pane| free(pane) == (false, false));
        pane.update(cx, |pane, cx| pane.press(Key::D, Modifiers::CONTROL, cx));
        until(&pane, cx, |pane| free(pane) == (true, true));
        // Another program in the shell's place, with its number and its marks.
        run(&pane, "exec sh -c \"printf '\\033]133;A\\007? \\033]133;B\\007'; exec cat\"", cx);
        let asks = |pane: &TerminalPane| pane.text().trim_end().ends_with("\n?");
        until(&pane, cx, |pane| asks(pane) && free(pane) == (true, false));
    }
}

/// What was typed before there was a prompt, and comes behind it a while later: a shell's
/// own files may do something in between.
#[gpui::test]
fn a_prompt_isnt_surely_free_before_what_was_typed_is_read(cx: &mut TestAppContext) {
    let Some((shell, file)) = shells().into_iter().find(|it| it.0.ends_with("zsh")) else {
        return;
    };
    let files = [(file, &*format!("{PROMPT}{HELD}"))];
    let (pane, cx) = open_shell_in(Some(shell), &files, TerminalSettings::default(), cx);
    let free = |pane: &TerminalPane| (pane.is_free(), pane.is_surely_free());
    until(&pane, cx, |pane| pane.text().contains("reads"));
    let goes = home(&pane, cx).join("go");
    let on = home(&pane, cx).join("on");
    pane.update(cx, |pane, cx| pane.type_text("ls", cx));
    std::fs::write(goes, "").unwrap();
    until(&pane, cx, |pane| free(pane).0);
    assert_eq!(pane.update(cx, |pane, _| free(pane)), (true, false), "it isn't read yet");
    std::fs::write(on, "").unwrap();
    until(&pane, cx, |pane| free(pane) == (false, false));
    pane.update(cx, |pane, cx| pane.press(Key::U, Modifiers::CONTROL, cx));
    until(&pane, cx, |pane| free(pane) == (true, true));
    run(&pane, "cat", cx);
    until(&pane, cx, |pane| !pane.is_shells()());
    assert_eq!(pane.update(cx, |pane, _| free(pane)), (false, false));
    pane.update(cx, |pane, cx| pane.press(Key::D, Modifiers::CONTROL, cx));
    until(&pane, cx, |pane| free(pane) == (true, true));
}
