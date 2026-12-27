//! Agents started from the app, in the person's own shell: made-up ones, that write down
//! what they were given.

use overterm_window::commands::{NewClaudeTab, NewCodexTab, NewPiTab};

use super::*;

/// What both do: their words and what they find around them go into files of their names,
/// and they stay until Return.
const AGENT: &str = r#"#!/bin/sh
name=${0##*/}
env > ~/$name.env
pwd > ~/$name.pwd
printf '%s\0' "$@" > ~/$name.making
mv ~/$name.making ~/$name.words
echo "$name is here"
read line
"#;

struct Rig {
    editing: Editing,
    window: WindowHandle<Workspace>,
    home: PathBuf,
}

impl Rig {
    /// `files` are what his shell reads as it starts, besides where the agents are.
    fn new(shell: &str, settings: &str, files: &str, cx: &mut TestAppContext) -> Self {
        cx.executor().allow_parking();
        cx.update(overterm_editor::init);
        let mut editing = cx.update(|cx| Editing::isolated_with(Some(settings), cx));
        editing.launch.shell = Some(shell.into());
        let home = editing.launch.platform.folders().path(Folder::Home).to_owned();
        std::fs::create_dir_all(home.join("bin")).unwrap();
        for name in ["claude", "codex"] {
            let file = home.join("bin").join(name);
            std::fs::write(&file, AGENT).unwrap();
            let may_run = std::os::unix::fs::PermissionsExt::from_mode(0o755);
            std::fs::set_permissions(&file, may_run).unwrap();
        }
        let own = if shell.ends_with("zsh") { ".zshrc" } else { ".profile" };
        std::fs::write(home.join(own), format!("PS1='$ '\nPATH=$HOME/bin:$PATH\n{files}")).unwrap();
        let first = First::Terminal(None);
        let window = cx.add_window(|window, cx| workspace(&editing, first, window, cx));
        window.update(cx, |_, window, _| window.activate_window()).unwrap();
        cx.run_until_parked();
        Self { editing, window, home }
    }

    fn inside(&self, cx: &TestAppContext) -> VisualTestContext {
        VisualTestContext::from_window(self.window.into(), cx)
    }

    fn does(&self, action: impl gpui::Action, cx: &mut TestAppContext) {
        self.inside(cx).dispatch_action(action);
        cx.run_until_parked();
    }

    /// The words that one was started with, once it was.
    fn words(&self, agent: &str, cx: &mut TestAppContext) -> Vec<String> {
        let file = self.home.join(format!("{agent}.words"));
        until(cx, "the agent runs", |_| file.exists());
        let words = std::fs::read_to_string(&file).unwrap();
        std::fs::remove_file(&file).unwrap();
        words.split_terminator('\0').map(str::to_owned).collect()
    }

    fn front(&self, cx: &mut TestAppContext) -> Entity<TerminalPane> {
        self.window.update(cx, |it, _, _| it.front_terminal().unwrap().clone()).unwrap()
    }

    /// The words in the bar of the pane in front.
    fn bar(&self, cx: &mut TestAppContext) -> Vec<Word> {
        let pane = self.front(cx);
        self.editing.agents.read_with(cx, |it, _| it.says_of(&pane).bar)
    }

    /// Why nothing was started, once that is said.
    fn refused(&self, cx: &mut TestAppContext) -> String {
        until(cx, "it says why not", |cx| {
            self.bar(cx).first().is_some_and(|it| it.is == WordIs::Pressed)
        });
        let word = self.bar(cx).remove(0);
        assert!(word.word.ends_with(" wasn’t started"), "{word:?}");
        assert!(word.says.ends_with(" Press to try again."), "{word:?}");
        word.says.trim_end_matches(" Press to try again.").to_owned()
    }

    fn presses_the_word(&self, cx: &mut TestAppContext) {
        let mut inside = self.inside(cx);
        let at = inside.debug_bounds("said in the bar").expect("a word in the bar").center();
        inside.simulate_click(at, Modifiers::none());
        cx.run_until_parked();
    }

    fn sets(&self, settings: &str, cx: &mut TestAppContext) {
        let file = self.editing.settings.read_with(cx, |it, _| it.file().to_owned());
        std::fs::write(file, settings).unwrap();
        self.editing.settings.update(cx, Settings::reload);
        cx.run_until_parked();
    }

    /// It is seen for what it is, by the shell's word for its line.
    fn is_called_claude(&self, cx: &mut TestAppContext) {
        let called = |it: &mut Workspace, _: &mut Window, cx: &mut Context<Workspace>| {
            let tab = it.tabs().selected_id().unwrap();
            it.called(tab, cx).remove(0).1
        };
        until(cx, "it has its name", |cx| self.window.update(cx, called).unwrap() == "Claude");
    }

    fn ready(&self, cx: &mut TestAppContext) {
        until(cx, "a prompt", |cx| {
            let pane = self.front(cx);
            pane.read_with(cx, |it, _| it.waits_for_a_line())()
        });
    }
}

/// Zsh, where there is one.
fn zsh() -> &'static str {
    let known = ["/bin/zsh", "/usr/bin/zsh"];
    known.into_iter().find(|it| std::path::Path::new(it).is_file()).unwrap_or("/bin/bash")
}

/// Reads its files until somebody says so.
const SLOW: &str = "while [ ! -e ~/go ]; do sleep 0.02; done\n";
/// What makes a checkout one that Terraform's writes are refused in.
const MARKED: &str = r#""terraform.productionPattern": "prod""#;

fn refuses(words: &[String], what: &str) -> bool {
    let rules = words.iter().skip_while(|it| *it != "--disallowedTools").skip(1);
    rules.take_while(|it| !it.starts_with("--")).any(|it| it.contains(what))
}

#[gpui::test]
fn an_agent_begins_in_a_tab_of_its_own(cx: &mut TestAppContext) {
    let rig = Rig::new(zsh(), "{}", "", cx);
    rig.does(NewClaudeTab, cx);
    assert_eq!(rig.window.update(cx, |it, _, _| it.tabs().len()).unwrap(), 2);
    let words = rig.words("claude", cx);
    assert!(words.contains(&"--mcp-config".to_owned()), "{words:?}");
    assert!(words.contains(&"--settings".to_owned()), "its hooks: {words:?}");
    assert!(refuses(&words, "kill") && !refuses(&words, "terraform"), "{words:?}");
    let given = std::fs::read_to_string(rig.home.join("claude.env")).unwrap();
    assert!(given.contains("OVERTERM_MCP_URL=http://127.0.0.1:"), "{given}");
    until(cx, "it is over with that", |cx| {
        let pane = rig.front(cx).entity_id();
        rig.editing.agents.read_with(cx, |it, _| it.started[&pane].runs())
    });
    assert_eq!(rig.bar(cx), []);
    rig.is_called_claude(cx);
    // The shell is there again after it.
    rig.inside(cx).simulate_keystrokes("enter");
    rig.ready(cx);
    until(cx, "it is over", |cx| rig.editing.agents.read_with(cx, |it, _| it.started.is_empty()));
}

/// More than 1,024 bytes at once a terminal cuts, unless the shell reads letter by letter.
#[gpui::test]
fn no_line_is_too_long(cx: &mut TestAppContext) {
    for shell in [zsh(), "/bin/bash"] {
        let long = "é'x ".repeat(1_000);
        let settings = format!(r#"{{ "agents.claudeArguments": "--say \"{long}\"", {MARKED} }}"#);
        let rig = Rig::new(shell, &settings, "sleep 0.3\n", cx);
        rig.does(NewClaudeTab, cx);
        let words = rig.words("claude", cx);
        assert!(words.contains(&long), "{shell}");
        assert!(refuses(&words, "terraform"), "{shell}");
        let bytes: usize = words.iter().map(String::len).sum();
        assert!(bytes > 11_000, "{shell}: {bytes}");
        rig.is_called_claude(cx);
    }
}

#[gpui::test]
fn it_waits_for_the_shell_and_goes_where_that_went(cx: &mut TestAppContext) {
    let rig = Rig::new(zsh(), "{}", &format!("mkdir ~/there; cd ~/there\n{SLOW}"), cx);
    rig.does(NewClaudeTab, cx);
    let says = |cx: &mut TestAppContext| rig.bar(cx).first().map(|it| it.word.to_string());
    assert_eq!(says(cx), None);
    until(cx, "it says that one comes", |cx| says(cx).is_some());
    assert_eq!(says(cx).unwrap(), "Starting Claude Code…");
    assert!(!rig.home.join("claude.words").exists());
    // What he sets by then holds for it.
    rig.sets(r#"{ "agents.claudeArguments": "--model other" }"#, cx);
    std::fs::write(rig.home.join("go"), "").unwrap();
    let words = rig.words("claude", cx);
    assert!(
        words.ends_with(&["--model".into(), "other".into()]) || words.contains(&"other".into())
    );
    let folder = std::fs::read_to_string(rig.home.join("claude.pwd")).unwrap();
    assert_eq!(folder.trim_end(), rig.home.join("there").to_str().unwrap());
}

#[gpui::test]
fn it_never_goes_behind_what_the_person_typed(cx: &mut TestAppContext) {
    let rig = Rig::new(zsh(), "{}", SLOW, cx);
    rig.does(NewClaudeTab, cx);
    rig.inside(cx).simulate_input("rm -r ");
    let why = rig.refused(cx);
    assert_eq!(why, "Something was typed into the shell before it was ready.");
    std::fs::write(rig.home.join("go"), "").unwrap();
    rig.ready(cx);
    let text = rig.front(cx).read_with(cx, |it, _| it.text());
    assert!(!text.contains("claude"), "{text}");
    // Then it takes the place of what he typed.
    rig.presses_the_word(cx);
    let words = rig.words("claude", cx);
    assert!(refuses(&words, "kill"), "{words:?}");
    until(cx, "nothing is said any more", |cx| rig.bar(cx).is_empty());
}

#[gpui::test]
fn a_shell_that_never_waits_is_given_up(cx: &mut TestAppContext) {
    let rig = Rig::new(zsh(), "{}", SLOW, cx);
    rig.editing.agents.update(cx, |it, _| it.patience = Duration::from_millis(300));
    rig.does(NewClaudeTab, cx);
    let why = rig.refused(cx);
    assert!(why.starts_with("The shell didn’t wait for a line within "), "{why}");
    std::fs::write(rig.home.join("go"), "").unwrap();
    rig.ready(cx);
    assert!(!rig.home.join("claude.words").exists());
    rig.editing.agents.update(cx, |it, _| it.patience = PATIENCE);
    rig.presses_the_word(cx);
    rig.words("claude", cx);
}

/// By the person's marks alone: nothing marked is nothing refused, and what can't be read
/// may be a mark.
#[gpui::test]
fn terraforms_writes_are_refused_where_something_is_marked(cx: &mut TestAppContext) {
    for (settings, is_refused) in [
        ("{}".to_owned(), false),
        (format!("{{ {MARKED} }}"), true),
        ("{ no settings at all".to_owned(), true),
        (format!(r#"{{ "terraform.agentWriteGuard": false, {MARKED} }}"#), false),
        (format!(r#"{{ "terraform.enabled": false, {MARKED} }}"#), false),
    ] {
        let rig = Rig::new(zsh(), &settings, "", cx);
        rig.does(NewClaudeTab, cx);
        assert_eq!(refuses(&rig.words("claude", cx), "terraform"), is_refused, "{settings}");
        // Codex knows no way to refuse one command, and its pane says so.
        rig.does(NewCodexTab, cx);
        rig.words("codex", cx);
        until(cx, "it says what isn't refused", |cx| !rig.bar(cx).is_empty());
        let word = rig.bar(cx).remove(0);
        assert_eq!(word.word == "terraform writes not guarded", is_refused, "{word:?}");
        assert_eq!(word.is, WordIs::Quiet);
        // Only as long as it runs.
        rig.inside(cx).simulate_keystrokes("enter");
        until(cx, "nothing is said of it", |cx| rig.bar(cx).is_empty());
    }
}

#[gpui::test]
fn what_cant_be_refused_or_found_isnt_started(cx: &mut TestAppContext) {
    let rig = Rig::new(zsh(), r#"{ "agents.piArguments": "--say 'open" }"#, "", cx);
    rig.does(NewPiTab, cx);
    let why = rig.refused(cx);
    assert_eq!(why, "Its arguments in Settings can’t be read: the quote ' isn't closed.");
    rig.sets("{}", cx);
    rig.presses_the_word(cx);
    assert_eq!(rig.refused(cx), "The shell knows no “pi”.");
}

/// Without its files it would be one that nothing is refused to.
#[gpui::test]
fn nothing_is_started_without_its_files(cx: &mut TestAppContext) {
    let rig = Rig::new(zsh(), "{}", SLOW, cx);
    rig.does(NewClaudeTab, cx);
    let folder = rig.editing.agents.read_with(cx, |it, _| it.folder.clone()).unwrap();
    std::fs::remove_dir_all(&folder).unwrap();
    std::fs::write(&folder, "in its place").unwrap();
    // The line is made anew for what he sets.
    rig.sets(r#"{ "agents.claudeArguments": "--model other" }"#, cx);
    std::fs::write(rig.home.join("go"), "").unwrap();
    let why = rig.refused(cx);
    assert!(why.starts_with("A file that it is started with isn’t there: "), "{why}");
    assert!(!rig.home.join("claude.words").exists());
    std::fs::remove_file(folder).unwrap();
}
