//! What a shell is started with so that it marks its prompts and commands
//! (OSC 133), says its folder (OSC 7) and the title, and has a bar for a cursor
//! at the prompt. The scripts are in `shell/`, written to the support folder
//! and read from there; nothing of the person's is changed. A shell that can't
//! be given its script safely starts as it would without.

use ghostty_config::{ShellFeatures, ShellIntegration};
use overterm_platform::process::{Command, Environment};
use std::ffi::{OsStr, OsString};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

const BASH: &str = include_str!("../shell/overterm.bash");
const FISH: &str = include_str!("../shell/overterm.fish");
const POWERSHELL: &str = include_str!("../shell/overterm.ps1");
const ZSH: &str = include_str!("../shell/overterm.zsh");
const ZSHENV: &str = include_str!("../shell/zshenv.zsh");

/// Read by the scripts, which take them out again: a program they start finds
/// none of these.
const FEATURES: &str = "OVERTERM_SHELL_FEATURES";
const ZDOTDIR: &str = "OVERTERM_ZDOTDIR";
const DATA_DIRS: &str = "OVERTERM_XDG_DATA_DIRS";

/// What the person asked for.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Integration {
    pub shell: ShellIntegration,
    pub features: ShellFeatures,
    /// The bar at the prompt blinks.
    pub blinks: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Bash,
    Fish,
    Zsh,
}

impl Integration {
    fn kind(self, name: &OsStr) -> Option<Kind> {
        match self.shell {
            ShellIntegration::None => None,
            ShellIntegration::Bash => Some(Kind::Bash),
            ShellIntegration::Fish => Some(Kind::Fish),
            ShellIntegration::Zsh => Some(Kind::Zsh),
            ShellIntegration::Detect => match name.to_str()? {
                "bash" => Some(Kind::Bash),
                "fish" => Some(Kind::Fish),
                "zsh" => Some(Kind::Zsh),
                _ => None,
            },
        }
    }

    fn said(self) -> String {
        let mut said = Vec::new();
        if self.features.cursor {
            said.push(if self.blinks { "cursor:blink" } else { "cursor" });
        }
        if self.features.title {
            said.push("title");
        }
        said.join(",")
    }
}

/// Known by their names: a dash before it is how a shell is told that it is a
/// login's, and other programs aren't told.
const SHELLS: &[&str] = &[
    "ash", "bash", "csh", "dash", "elvish", "fish", "ksh", "mksh", "nu", "pwsh", "sh", "tcsh",
    "xonsh", "zsh",
];

/// By its name, and Windows' own too.
pub(crate) fn is_a_shell(program: &Path) -> bool {
    let name = program.file_stem().and_then(OsStr::to_str).unwrap_or_default();
    SHELLS.iter().chain(&["cmd", "powershell"]).any(|it| name.eq_ignore_ascii_case(it))
}

/// What is started, and with which arguments.
pub(crate) struct Shell {
    pub program: PathBuf,
    pub arguments: Vec<String>,
    /// The arguments as they were written, which is how Windows hands them on.
    #[cfg(windows)]
    line: Option<String>,
    pub login: bool,
}

impl Shell {
    pub fn with(program: PathBuf, arguments: Vec<String>) -> Self {
        let name = program.file_name().and_then(OsStr::to_str);
        let login = name.is_some_and(|name| SHELLS.contains(&name));
        Self {
            program,
            arguments,
            #[cfg(windows)]
            line: None,
            login,
        }
    }

    pub fn with_line(program: PathBuf, line: &str) -> Self {
        let words = line.split_whitespace().map(str::to_owned).collect();
        Self {
            #[cfg(windows)]
            line: Some(line.to_owned()),
            ..Self::with(program, words)
        }
    }

    /// The person's own.
    pub fn login(program: PathBuf) -> Self {
        Self { login: true, ..Self::with(program, Vec::new()) }
    }

    fn name(&self) -> &OsStr {
        self.program.file_name().unwrap_or(OsStr::new("sh"))
    }

    /// Its own arguments, after those that `command` has.
    fn told(&self, command: Command) -> Command {
        #[cfg(windows)]
        if let Some(line) = &self.line {
            return command.raw(line);
        }
        command.args(&self.arguments)
    }
}

/// How shells are given ours.
pub(crate) struct Scripts {
    pub integration: Integration,
    /// Where they are written, if they can be.
    pub support: Option<PathBuf>,
    /// An isolated run's own.
    pub home: Option<PathBuf>,
}

impl Scripts {
    pub fn command(&self, shell: Shell, mut environment: Environment) -> Command {
        if cfg!(windows) {
            return self.on_windows(shell, environment);
        }
        let name = shell.name().to_owned();
        if let Some(Given::Arguments(arguments)) = self.give(&shell, &mut environment) {
            return Command::new(shell.program, environment).named(name).args(arguments);
        }
        let mut named = OsString::from(if shell.login { "-" } else { "" });
        named.push(name);
        Command::new(shell.program, environment).named(named).args(shell.arguments)
    }

    /// Not to one with arguments that say more than that it is a person's:
    /// some keep a shell from its files, and it would leave what was meant for
    /// ours to the programs it starts.
    pub fn give(&self, shell: &Shell, environment: &mut Environment) -> Option<Given> {
        self.give_as(self.integration.kind(shell.name())?, shell, environment)
    }

    fn give_as(&self, kind: Kind, shell: &Shell, to: &mut Environment) -> Option<Given> {
        let usual = ["-i", "-l", "-il", "-li", "--interactive", "--login"];
        if !shell.arguments.iter().all(|argument| usual.contains(&argument.as_str())) {
            return None;
        }
        let root = self.support.as_ref()?.join("shell-integration");
        let given = give(kind, to, &root)?;
        to.set(FEATURES, self.integration.said());
        Some(given)
    }

    /// PowerShell and Git's bash have scripts there, and `cmd` a prompt that
    /// says what one can.
    fn on_windows(&self, shell: Shell, environment: Environment) -> Command {
        let name = shell.program.file_stem().unwrap_or_default().to_ascii_lowercase();
        match name.to_str() {
            Some("pwsh" | "powershell") => self.powershell(shell, environment),
            Some("cmd") => self.cmd(shell, environment),
            Some("bash") if is_for_windows(&shell.program) => self.bash(shell, environment),
            _ => shell.told(Command::new(&shell.program, environment)),
        }
    }

    /// An isolated run's has `profile.ps1` of its own home and not the
    /// person's, which PowerShell finds by the registry, whatever home it is
    /// told of.
    fn powershell(&self, shell: Shell, mut environment: Environment) -> Command {
        // The command is the last argument, and takes in all that follows.
        let takes = leave_a_prompt(&shell.arguments);
        let support = self
            .support
            .as_ref()
            .filter(|_| takes && self.integration.shell != ShellIntegration::None);
        let script = support.and_then(|support| {
            let folder = support.join("shell-integration").join("powershell");
            write_whole(&folder, "overterm.ps1", POWERSHELL.as_bytes()).ok()
        });
        if script.is_some() {
            environment.set(FEATURES, self.integration.said());
        }
        let mut command = Command::new(&shell.program, environment);
        if self.home.is_some() {
            command = command.arg("-NoProfile");
        }
        command = shell.told(command);
        if !takes {
            return command;
        }
        // It begins with its makers' name otherwise.
        command = command.arg("-NoLogo");
        let mut run = Vec::new();
        if let Some(home) = &self.home {
            let profile = home.join("profile.ps1");
            run.extend(profile.is_file().then(|| format!(". {}", read(&profile))));
        }
        run.extend(script.map(|script| format!("if ({ALLOWED}) {{ & {} }}", read(&script))));
        if run.is_empty() {
            return command;
        }
        command.args(["-NoExit".to_owned(), "-Command".to_owned(), run.join("; ")])
    }

    /// `cmd` reads no file and runs nothing at its prompt, but the prompt is
    /// text with a few words of its own (`prompt /?`), and that it takes from
    /// its environment. Another that it starts has the same.
    fn cmd(&self, shell: Shell, mut environment: Environment) -> Command {
        if self.integration.shell != ShellIntegration::None
            && cmd_asks(&shell.arguments)
            && let Some(prompt) = self.prompt(environment.get("PROMPT"))
        {
            environment.set("PROMPT", prompt);
        }
        let command = Command::new(&shell.program, environment);
        // What the registry has it run first is the person's.
        let command = if self.home.is_some() { command.arg("/d") } else { command };
        shell.told(command)
    }

    /// The one that comes with Git, MSYS2 or Cygwin.
    fn bash(&self, mut shell: Shell, mut environment: Environment) -> Command {
        // Without this word their profile for a login goes home, wherever the
        // pane was opened.
        if environment.get("CHERE_INVOKING").is_none() {
            environment.set("CHERE_INVOKING", "1");
        }
        if let Some(home) = &self.home {
            environment.set("HOME", home);
        }
        let is_on = self.integration.shell != ShellIntegration::None;
        let given = is_on.then(|| self.give_as(Kind::Bash, &shell, &mut environment)).flatten();
        if let Some(Given::Arguments(arguments)) = given {
            shell = Shell::with_line(shell.program, &line_for_bash(&arguments));
        } else if shell.login {
            shell = Shell::with_line(shell.program, "--login");
        }
        let command = Command::new(&shell.program, environment);
        shell.told(command)
    }

    /// The marks around theirs, the folder and the title, unless it has marks
    /// already: ours from a `cmd` around it, or their own.
    ///
    /// That a command starts and how one ended can't be said, nor that the
    /// cursor is a bar here and none in what runs. The first word takes the
    /// keyboard back from a program that asked for keys in Kitty's way and
    /// died. `I` in place of `B` says that what is typed ends with its line,
    /// since nobody says that it has.
    fn prompt(&self, theirs: Option<&OsStr>) -> Option<String> {
        let theirs = theirs.map_or(Some("$P$G"), OsStr::to_str);
        let theirs = theirs.filter(|theirs| !theirs.contains("]133;"))?;
        let title = if self.integration.features.title { r"$E]2;$P$E\" } else { "" };
        let before = format!(r"$E[=0u{title}$E]9;9;$P$E\$E]133;A;redraw=0;cl=line$E\");
        Some(format!(r"{before}{theirs}$E]133;I$E\"))
    }
}

/// Whether a `bash` is Windows' own kind, by the library that all of them need:
/// beside it, or where Git keeps it for the one in its `bin`, which only starts
/// the real one. The one in the system's folder is WSL's: what it starts is a
/// Linux, which our files are not in.
fn is_for_windows(program: &Path) -> bool {
    let Some(folder) = program.parent() else { return false };
    let gits = folder.parent().map(|root| root.join("usr").join("bin"));
    [Some(folder.to_owned()), gits].into_iter().flatten().any(|folder| {
        ["msys-2.0.dll", "cygwin1.dll"].iter().any(|library| folder.join(library).is_file())
    })
}

/// Each in quotes and with no backslash: these programs take their line apart
/// in their own way, in which a word without quotes may be a pattern for files.
fn line_for_bash(arguments: &[String]) -> String {
    let quoted = arguments.iter().map(|one| format!("\"{}\"", one.replace('\\', "/")));
    quoted.collect::<Vec<_>>().join(" ")
}

/// Whether `cmd` asks for commands with these arguments: not after `/c`, and
/// what follows `/k` is a command's.
fn cmd_asks(arguments: &[String]) -> bool {
    let switches = arguments.iter().filter_map(|argument| argument.strip_prefix('/'));
    let mut letters = switches.flat_map(|switches| switches.split('/')).filter_map(|switch| {
        let letter = switch.chars().next()?.to_ascii_lowercase();
        ['c', 'k', 'r'].contains(&letter).then_some(letter)
    });
    letters.next().is_none_or(|letter| letter == 'k')
}

/// Whether PowerShell still asks for commands with these arguments. It takes
/// them shortened too.
fn leave_a_prompt(arguments: &[String]) -> bool {
    let mut arguments = arguments.iter().map(|argument| argument.to_ascii_lowercase());
    while let Some(argument) = arguments.next() {
        let is = |known: &str, least: usize| {
            argument.len() >= least && known.starts_with(argument.as_str())
        };
        if is("-executionpolicy", 3) || argument == "-ep" {
            arguments.next();
        } else if !["-nologo", "-noprofile", "-noexit", "-login"].iter().any(|word| is(word, 4)) {
            return false;
        }
    }
    true
}

/// Not where an administrator lets only signed scripts run: that is said by
/// policy, or by a language that is only a part of PowerShell's.
///
/// The cmdlet with its module, as in the script: by its name alone PowerShell
/// reads every module there is until one has it: with hundreds of them, in a
/// home that has no list of theirs yet, the first prompt took more than 20 s.
const ALLOWED: &str = "$ExecutionContext.SessionState.LanguageMode -eq 'FullLanguage' -and \
    -not ('MachinePolicy', 'UserPolicy' | \
    Where-Object { 'AllSigned', 'Restricted' -contains \
    (Microsoft.PowerShell.Security\\Get-ExecutionPolicy -Scope $_) })";

/// A script as text: Windows runs no script files until a person turns them
/// on, and that is theirs to do.
fn read(script: &Path) -> String {
    let path = script.to_string_lossy().replace('\'', "''");
    format!("([ScriptBlock]::Create([IO.File]::ReadAllText('{path}')))")
}

pub(crate) enum Given {
    /// By the environment alone: it stays a login shell.
    Environment,
    /// By arguments, to a shell that isn't told it is a login's.
    Arguments(Vec<String>),
}

fn give(kind: Kind, environment: &mut Environment, root: &Path) -> Option<Given> {
    match kind {
        Kind::Zsh => {
            // One that looks at ZDOTDIR before us would take our folder for
            // the person's.
            if ["/etc/zshenv", "/etc/zsh/zshenv"].iter().any(|file| names(file, b"ZDOTDIR")) {
                return None;
            }
            let folder = root.join("zsh");
            write_whole(&folder, ".zshenv", ZSHENV.as_bytes()).ok()?;
            write_whole(&folder, "overterm.zsh", ZSH.as_bytes()).ok()?;
            if let Some(theirs) = environment.get("ZDOTDIR").map(OsStr::to_owned) {
                environment.set(ZDOTDIR, theirs);
            }
            environment.set("ZDOTDIR", folder);
            Some(Given::Environment)
        }
        Kind::Bash => {
            // Then it reads no file it is given.
            if environment.get("POSIXLY_CORRECT").is_some() {
                return None;
            }
            let file = write_whole(&root.join("bash"), "overterm.bash", BASH.as_bytes()).ok()?;
            Some(Given::Arguments(vec![
                "--rcfile".into(),
                file.into_os_string().into_string().ok()?,
            ]))
        }
        Kind::Fish => {
            let share = root.join("share");
            let folder = share.join("fish").join("vendor_conf.d");
            write_whole(&folder, "overterm.fish", FISH.as_bytes()).ok()?;
            let theirs = environment.get("XDG_DATA_DIRS").map(OsStr::to_owned);
            let mut dirs = share.into_os_string();
            dirs.push(":");
            // What it stands for when it isn't set.
            dirs.push(theirs.as_deref().unwrap_or(OsStr::new("/usr/local/share:/usr/share")));
            if let Some(theirs) = theirs {
                environment.set(DATA_DIRS, theirs);
            }
            environment.set("XDG_DATA_DIRS", dirs);
            Some(Given::Environment)
        }
    }
}

fn names(file: &str, word: &[u8]) -> bool {
    std::fs::read(file).is_ok_and(|text| text.windows(word.len()).any(|part| part == word))
}

/// Writes a file whole at once, if it isn't there already: a shell of another
/// window may be reading it.
pub(crate) fn write_whole(folder: &Path, name: &str, bytes: &[u8]) -> io::Result<PathBuf> {
    use std::sync::atomic::{AtomicU32, Ordering};
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let file = folder.join(name);
    if std::fs::read(&file).is_ok_and(|there| there == bytes) {
        return Ok(file);
    }
    std::fs::create_dir_all(folder)?;
    let count = COUNT.fetch_add(1, Ordering::Relaxed);
    let part = folder.join(format!(".{name}.{}.{count}", std::process::id()));
    let mut out = std::fs::File::create(&part)?;
    out.write_all(bytes)?;
    drop(out);
    std::fs::rename(&part, &file)?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: Integration = Integration {
        shell: ShellIntegration::Detect,
        features: ShellFeatures { cursor: true, title: true },
        blinks: true,
    };

    #[test]
    fn a_shell_is_known_by_its_name_unless_one_is_named() {
        let kind = |shell, name| Integration { shell, ..ALL }.kind(OsStr::new(name));
        use ShellIntegration::{Bash, Detect, None as Never};
        assert_eq!(kind(Detect, "zsh"), Some(Kind::Zsh));
        assert_eq!(kind(Detect, "fish"), Some(Kind::Fish));
        assert_eq!(kind(Detect, "sh"), None);
        assert_eq!(kind(Bash, "bash-5.3"), Some(Kind::Bash));
        assert_eq!(kind(Never, "zsh"), None);
    }

    #[test]
    fn the_features_are_told_as_the_scripts_read_them() {
        let said = |cursor, title, blinks| {
            Integration { features: ShellFeatures { cursor, title }, blinks, ..ALL }.said()
        };
        assert_eq!(said(true, true, true), "cursor:blink,title");
        assert_eq!(said(true, false, false), "cursor");
        assert_eq!(said(false, false, true), "");
    }

    #[cfg(unix)]
    #[test]
    fn fish_finds_the_folder_before_its_own_and_what_was_there_is_kept() {
        let root = overterm_platform::Platform::isolated(overterm_platform::App::OVERTERM).unwrap();
        let root = root.folders().make(overterm_platform::Folder::Support).unwrap();
        let get = |environment: &Environment, name: &str| {
            environment.get(name).map(|value| value.to_str().unwrap().to_owned())
        };
        for (theirs, after) in [(None, "/usr/local/share:/usr/share"), (Some("/a:/b"), "/a:/b")] {
            let mut environment = Environment::empty();
            if let Some(theirs) = theirs {
                environment.set("XDG_DATA_DIRS", theirs);
            }
            assert!(matches!(give(Kind::Fish, &mut environment, &root), Some(Given::Environment)));
            let dirs = get(&environment, "XDG_DATA_DIRS").unwrap();
            let (ours, rest) = dirs.split_once(':').unwrap();
            assert_eq!(rest, after);
            assert_eq!(get(&environment, DATA_DIRS).as_deref(), theirs);
            let file = Path::new(ours).join("fish/vendor_conf.d/overterm.fish");
            assert_eq!(std::fs::read_to_string(file).unwrap(), FISH);
        }
    }

    #[test]
    fn the_prompt_of_cmd_is_theirs_with_marks_around_it() {
        let prompt = |title, theirs: Option<&str>| {
            let features = ShellFeatures { cursor: true, title };
            let integration = Integration { features, ..ALL };
            Scripts { integration, support: None, home: None }.prompt(theirs.map(OsStr::new))
        };
        let usual = prompt(true, None).unwrap();
        assert!(usual.contains(r"$E]2;$P$E\") && usual.contains(r"$E\$P$G$E]133;I"), "{usual}");
        assert!(!prompt(false, None).unwrap().contains("]2;"));
        assert!(prompt(true, Some("$T $$ ")).unwrap().contains(r"$E\$T $$ $E]133;I"));
        assert_eq!(prompt(true, Some(&usual)), None);
    }

    #[test]
    fn cmd_asks_unless_it_is_given_a_command_alone() {
        let asks =
            |line: &str| cmd_asks(&line.split_whitespace().map(str::to_owned).collect::<Vec<_>>());
        for line in ["", "/d", "/k", "/D /K dir /c", "/v:on /kdir", "/q/k", "/e:off"] {
            assert!(asks(line), "{line}");
        }
        for line in ["/c dir", "/C", "/d /s /c \"a b\"", "/s/c dir", "/cdir /k", "/r dir"] {
            assert!(!asks(line), "{line}");
        }
    }

    /// By the layout of their files alone.
    #[test]
    fn bash_on_windows_is_known_by_its_library() {
        let platform = overterm_platform::Platform::isolated(overterm_platform::App::OVERTERM);
        let platform = platform.unwrap();
        let root = platform.folders().make(overterm_platform::Folder::Support).unwrap();
        for file in [
            "Git/bin/bash.exe",
            "Git/usr/bin/bash.exe",
            "Git/usr/bin/msys-2.0.dll",
            "cygwin/bin/bash.exe",
            "cygwin/bin/cygwin1.dll",
            "System32/bash.exe",
        ] {
            let file = root.join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, "").unwrap();
        }
        let starts = |shell, program: &str, arguments: &str| {
            let integration = Integration { shell, ..ALL };
            let support = Some(root.join("a b"));
            let scripts = Scripts { integration, support, home: None };
            let shell = Shell::with_line(root.join(program), arguments);
            format!("{:?}", scripts.on_windows(shell, Environment::empty()))
        };
        use ShellIntegration::{Detect, None as Never};
        for program in ["Git/bin/bash.exe", "Git/usr/bin/bash.exe", "cygwin/bin/bash.exe"] {
            for (shell, arguments, is_given) in [
                (Detect, "", true),
                (Detect, "-l -i", true),
                (Detect, "-c ls", false),
                (Detect, "script.sh", false),
                (Never, "-l", false),
            ] {
                let said = starts(shell, program, arguments);
                assert_eq!(said.contains(FEATURES), is_given, "{program} {arguments}: {said}");
                assert!(said.contains("CHERE_INVOKING"), "{said}");
            }
        }
        let wsl = starts(Detect, "System32/bash.exe", "");
        assert!(!wsl.contains(FEATURES) && !wsl.contains("CHERE_INVOKING"), "{wsl}");
        let line = line_for_bash(&["--rcfile".into(), r"C:\a b\overterm.bash".into()]);
        assert_eq!(line, r#""--rcfile" "C:/a b/overterm.bash""#);
    }

    #[test]
    fn a_shell_whose_script_cannot_be_written_starts_plain() {
        let scripts = Scripts { integration: ALL, support: None, home: None };
        let command = scripts.command(Shell::login("/bin/bash".into()), Environment::empty());
        let said = format!("{command:?}");
        assert!(!said.contains("rcfile") && !said.contains(FEATURES), "{said}");
    }
}
