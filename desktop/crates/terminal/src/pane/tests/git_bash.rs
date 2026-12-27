//! What `overterm.bash` tells the pane from Git for Windows' bash, where
//! somebody has it: nobody else's folders have the names that it gives them.

use super::protocols::steps;
use super::told::*;
use super::*;
use ghostty_vt::{CommandStep, CursorShape};
use overterm_platform::App as Name;
use overterm_platform::process::warden::Guard;

/// The one that people start and the one it starts, in Git's usual places.
fn shells() -> Vec<PathBuf> {
    let places =
        [("ProgramFiles", "Git"), ("ProgramFiles(x86)", "Git"), ("LocalAppData", r"Programs\Git")];
    let mut places = places.into_iter().filter_map(|(folder, rest)| {
        let root = PathBuf::from(std::env::var_os(folder)?).join(rest);
        root.join(r"bin\bash.exe").is_file().then_some(root)
    });
    let Some(root) = places.next() else {
        // GitHub's machines have it: there a test that did nothing would say
        // that all is well.
        assert!(std::env::var_os("GITHUB_ACTIONS").is_none(), "Git isn't in its usual places");
        eprintln!("skipped: Git for Windows isn't here");
        return Vec::new();
    };
    [r"bin\bash.exe", r"usr\bin\bash.exe"].map(|shell| root.join(shell)).into()
}

/// Its own profile makes another, which this file is read after.
const PROFILE: (&str, &str) = (".bash_profile", "PS1='$ '\n");

#[gpui::test]
fn gits_bash_marks_its_prompts_and_commands(cx: &mut TestAppContext) {
    for shell in shells() {
        let (pane, cx) = open_shell_in(shell.to_str(), &[PROFILE], TerminalSettings::default(), cx);
        let (all, _watching) = steps(&pane, cx);
        until(&pane, cx, |pane| prompts(pane, 1));
        let line = "sleep 0.05; (exit 7)";
        let one = told(&pane, line, &all, cx);
        assert_eq!(one[0], CommandStep::Output { command: Some(line.to_owned()) });
        assert_eq!(ended(&one).map(|(code, _)| code), Some(7), "{one:?}");
        let one = told(&pane, "cmd //c exit 9", &all, cx);
        assert_eq!(ended(&one).map(|(code, _)| code), Some(9), "{one:?}");
        told(&pane, "env | grep -c OVERTERM_SHELL", &all, cx);
        until(&pane, cx, |pane| pane.text().contains("\n0\n"));
    }
}

#[gpui::test]
fn gits_bash_says_its_folder_the_title_and_has_a_bar_at_the_prompt(cx: &mut TestAppContext) {
    for shell in shells() {
        // Opened in another folder than its home, where it is to stay.
        let platform = Platform::isolated(Name::OVERTERM).unwrap();
        let home = platform.folders().path(overterm_platform::Folder::Home).to_owned();
        std::fs::write(home.join(PROFILE.0), PROFILE.1).unwrap();
        let first = home.join("first");
        std::fs::create_dir(&first).unwrap();
        let launch = Launch {
            platform,
            processes: Processes::new(Guard::Nobody).unwrap(),
            directory: Some(first.clone()),
            shell: Some(shell),
            started: Arc::default(),
            variables: Vec::new(),
        };
        let (pane, cx) = open_launch(launch, TerminalSettings::default(), cx);
        let said = Arc::new(Mutex::new((PathBuf::new(), String::new())));
        let telling = Arc::clone(&said);
        let _watching = cx.update(|_, cx| {
            cx.subscribe(&pane, move |_, event, _| {
                let mut told = telling.lock().unwrap();
                match event {
                    PaneEvent::Said(Event::Directory(directory)) => {
                        assert!(directory.host.is_some());
                        told.0.clone_from(&directory.path);
                    }
                    PaneEvent::Title(title) => told.1.clone_from(title),
                    _ => {}
                }
            })
        });
        let is_in = |folder: &std::path::Path| {
            let said = said.lock().unwrap().0.canonicalize();
            said.is_ok_and(|said| said == folder.canonicalize().unwrap())
        };
        let shape = |pane: &TerminalPane| pane.terminal.frame().cursor.shape;
        until(&pane, cx, |pane| prompts(pane, 1) && shape(pane) == CursorShape::Bar);
        until(&pane, cx, |_| is_in(&first));
        let name = "a b%20;#ş";
        run(&pane, &format!("mkdir '{name}'; cd '{name}'"), cx);
        until(&pane, cx, |_| said.lock().unwrap().0.ends_with(name));
        assert!(is_in(&first.join(name)));
        run(&pane, "cat", cx);
        until(&pane, cx, |pane| shape(pane) == CursorShape::Block);
        until(&pane, cx, |_| said.lock().unwrap().1 == "cat");
        pane.update(cx, |pane, cx| pane.press(Key::D, Modifiers::CONTROL, cx));
        until(&pane, cx, |_| said.lock().unwrap().1.ends_with(name));
        until(&pane, cx, |pane| shape(pane) == CursorShape::Bar);
        // One that Windows has no letter for: Git's own.
        run(&pane, "cd /usr/bin", cx);
        until(&pane, cx, |_| said.lock().unwrap().0.join("msys-2.0.dll").is_file());
    }
}

#[gpui::test]
fn a_click_moves_the_cursor_in_gits_bash(cx: &mut TestAppContext) {
    for shell in shells() {
        let (pane, cx) = open_shell_in(shell.to_str(), &[PROFILE], TerminalSettings::default(), cx);
        until(&pane, cx, |pane| prompts(pane, 1));
        pane.update(cx, |pane, cx| pane.type_text("echo abcdef", cx));
        let at = |line: &str, col: u16, cx: &mut VisualTestContext| {
            until(&pane, cx, |pane| {
                let cursor = pane.terminal.frame().cursor.at;
                find(pane, line).is_some_and(|(_, row)| cursor == Some((col, row)))
            });
        };
        at("$ echo abcdef", 13, cx);
        click_and_type(&pane, "echo abcdef", 7, "1", cx);
        at("$ echo ab1cdef", 10, cx);
        click_and_type(&pane, "ab1cdef", 20, "2", cx);
        at("$ echo ab1cdef2", 15, cx);
    }
}
