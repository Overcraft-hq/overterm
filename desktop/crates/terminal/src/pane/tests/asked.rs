//! What a pane starts when the configuration says it.

use super::protocols::steps;
use super::told::*;
use super::*;
use ghostty_config::Command as Asked;
use overterm_platform::process::warden::Guard;

fn launch(shell: Option<&str>) -> Launch {
    Launch {
        platform: Platform::isolated(overterm_platform::App::OVERTERM).unwrap(),
        processes: Processes::new(Guard::Nobody).unwrap(),
        directory: None,
        shell: shell.map(PathBuf::from),
        started: Arc::default(),
        variables: Vec::new(),
    }
}

fn starts(command: Asked) -> TerminalSettings {
    TerminalSettings { command: Some(command), ..TerminalSettings::default() }
}

/// Says a word and stays, which takes the system's shell.
fn says(word: &str) -> Asked {
    let line = if cfg!(windows) { "echo WORD& cmd /d /k" } else { "echo WORD; exec cat" };
    Asked::Line(line.replace("WORD", word))
}

#[gpui::test]
fn the_first_pane_of_an_app_can_have_a_command_of_its_own(cx: &mut TestAppContext) {
    let launch = launch(None);
    let settings =
        TerminalSettings { initial_command: Some(says("first")), ..starts(says("second")) };
    {
        let (pane, cx) = open_launch(launch.clone(), settings.clone(), cx);
        until(&pane, cx, |pane| pane.text().starts_with("first"));
        // The configuration changed: this pane keeps what it has.
        let settings = TerminalSettings { initial_command: Some(says("late")), ..settings.clone() };
        cx.update(|window, cx| pane.update(cx, |pane, cx| pane.apply(settings, window, cx)));
        assert!(pane.update(cx, |pane, _| pane.text()).starts_with("first"));
    }
    {
        let (pane, cx) = open_launch(launch.clone(), settings.clone(), cx);
        until(&pane, cx, |pane| pane.text().starts_with("second"));
    }
    let (pane, cx) = open_launch(launch, starts(says("third")), cx);
    until(&pane, cx, |pane| pane.text().starts_with("third"));
}

#[gpui::test]
fn the_shell_the_app_asks_for_comes_before_the_configurations(cx: &mut TestAppContext) {
    let shell = if cfg!(windows) { "cmd" } else { "/bin/sh" };
    let settings =
        TerminalSettings { initial_command: Some(says("first")), ..starts(says("second")) };
    let (pane, cx) = open_launch(launch(Some(shell)), settings, cx);
    run(&pane, if cfg!(windows) { "set /a 40+2" } else { "echo $((40 + 2))" }, cx);
    until(&pane, cx, |pane| pane.text().contains("42"));
    let text = pane.update(cx, |pane, _| pane.text());
    assert!(!text.contains("first") && !text.contains("second"), "{text}");
}

#[gpui::test]
fn a_command_that_is_not_there_is_told_of_in_the_pane(cx: &mut TestAppContext) {
    let (pane, cx) = open_launch(launch(None), starts(Asked::Line("nosuch -l".into())), cx);
    until(&pane, cx, |pane| pane.text().contains("is not in PATH."));
    let text = pane.update(cx, |pane, _| pane.text());
    assert!(text.contains("could not be started: nosuch, the command"), "{text}");
}

/// Each with whether it is given its script.
#[gpui::test]
fn a_shell_of_the_configurations_is_told_to_mark_its_prompts_too(cx: &mut TestAppContext) {
    let direct = |line: &str| Asked::Direct(line.split(' ').map(str::to_owned).collect());
    let line = |line: String| Asked::Line(line);
    #[cfg(unix)]
    let all = ["/bin/zsh", "/usr/bin/zsh", "/bin/bash"]
        .into_iter()
        .filter(|shell| std::path::Path::new(shell).is_file())
        .flat_map(|shell| {
            let without = if shell.ends_with("zsh") { "-o vi" } else { "--norc" };
            [
                (line(shell.to_owned()), true),
                (line(format!("{shell} -il")), true),
                (direct(&format!("{shell} -l")), true),
                (Asked::Shell(shell.to_owned()), true),
                (line(format!("TERM=$TERM {shell}")), false),
                (line(format!("{shell} {without}")), false),
            ]
        });
    // The last reads no profile, so it is told on its line which modules there
    // are: its `echo` would be looked for in all of the machine's.
    #[cfg(windows)]
    let all = [
        (line("powershell".into()), true),
        (line("powershell -nol -ExecutionPolicy Bypass".into()), true),
        (direct("powershell -NoLogo"), true),
        (
            line(
                "powershell -NoLogo -NoExit -Command $env:PSModulePath = $PSHOME + '\\Modules'; \
                 function prompt { '$ ' }"
                    .into(),
            ),
            false,
        ),
    ];
    for (command, marks) in all {
        let said = format!("{command:?}");
        let launch = launch(None);
        let home = launch.platform.folders().path(overterm_platform::Folder::Home);
        let windows = "$env:PSModulePath = \"$PSHOME\\Modules\"; function prompt { '$ > ' }";
        for name in [".zshrc", ".profile", ".bashrc"] {
            std::fs::write(home.join(name), "PS1='$ '; LOGIN=$LOGIN${ZSH_VERSION-yes}\n").unwrap();
        }
        std::fs::write(home.join(".zprofile"), "LOGIN=yes\n").unwrap();
        std::fs::write(home.join("profile.ps1"), windows).unwrap();
        // Any that is given a script, but for what a Linux's `sh` starts.
        let login = marks && (cfg!(target_os = "macos") || !matches!(command, Asked::Shell(_)));
        let settings = starts(command);
        let (pane, cx) = open_launch(launch, settings, cx);
        let (all, _watching) = steps(&pane, cx);
        until(&pane, cx, |pane| prompts(pane, 1));
        if marks {
            until(&pane, cx, |_| !all.lock().unwrap().is_empty());
        }
        run(&pane, "echo wo''rks", cx);
        until(&pane, cx, |pane| pane.text().contains("\nworks") && prompts(pane, 2));
        assert_eq!(!all.lock().unwrap().is_empty(), marks, "{said}");
        if login && cfg!(unix) {
            run(&pane, "echo \"login ${LOGIN%$ZSH_VERSION}\"", cx);
            until(&pane, cx, |pane| pane.text().contains("\nlogin yes"));
        }
    }
}

/// What the host gives a pane is in the environment of all that runs there, and
/// the pane says what it started.
#[gpui::test]
fn the_hosts_variables_and_the_panes_root(cx: &mut TestAppContext) {
    let variables = vec![("OVERTERM_TAB_ID".to_owned(), "7-of-this-run".to_owned())];
    let shell = if cfg!(windows) { "cmd" } else { "/bin/sh" };
    let launch = Launch { variables, ..launch(Some(shell)) };
    let (pane, cx) = open_launch(launch, TerminalSettings::default(), cx);
    // Of a program that the shell starts, as its own words.
    let line = match cfg!(windows) {
        true => "cmd /c echo it is %OVERTERM_TAB_ID%",
        false => "/bin/sh -c 'echo it is $OVERTERM_TAB_ID; echo by $PPID'",
    };
    run(&pane, line, cx);
    until(&pane, cx, |pane| pane.text().contains("it is 7-of-this-run"));
    let root = pane.read_with(cx, |it, _| it.root()).unwrap();
    assert_eq!(ProcessId::of(root.pid()), Some(root));
    if cfg!(unix) {
        let by = format!("by {}", root.pid());
        until(&pane, cx, |pane| pane.text().contains(&by));
    }
}
