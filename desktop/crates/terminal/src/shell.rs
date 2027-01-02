//! The person's shell: which program, and what it finds in its environment.

use crate::asked;
use crate::integration::{Integration, Scripts, Shell, write_whole};
use overterm_platform::process::{Command, Environment};
use overterm_platform::{Folder, Platform};
use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};

/// What Ghostty calls itself to programs. They know it by this name, and the
/// terminal is its core's: the Swift app says the same.
const NAME: &str = "ghostty";
const VERSION: &str = "1.4.0";
pub(crate) const TERM: &str = "xterm-ghostty";

/// The description of the terminal that programs look `TERM` up in: Ghostty's
/// own (MIT, as all we use of it), compiled by its build.
const TERMINFO: &[u8] = include_bytes!("../terminfo/xterm-ghostty");

impl crate::Launch {
    /// The shell that a pane starts, to ask it something. None where `settings` start
    /// something else in its place.
    pub fn own_shell(&self, settings: &crate::TerminalSettings) -> Option<PathBuf> {
        let program = self.shell.as_deref().map(Path::as_os_str);
        let is_own = program.is_some() || settings.command.is_none();
        is_own.then(|| shell(program, &self.platform.environment()))
    }
}

/// A login shell, as a person's terminal starts one, or what the configuration
/// asks for in its place, unless it is `program` that is wanted. In
/// `directory`, or at home. Blocks: it reads the disk.
///
/// An error is a sentence without its full stop.
pub fn login_shell(
    platform: &Platform,
    program: Option<PathBuf>,
    asked: Option<&ghostty_config::Command>,
    directory: Option<PathBuf>,
    integration: Integration,
    variables: Vec<(String, String)>,
) -> Result<Command, String> {
    let home = platform.folders().path(Folder::Home).to_owned();
    let mut environment = platform.environment();
    let shell = shell(program.as_deref().map(Path::as_os_str), &environment);
    let directory = directory.filter(|folder| folder.is_dir()).unwrap_or(home);
    // What a Unix shell and what it starts look at. On Windows the description
    // is one only programs brought along could read, by a path they don't
    // understand.
    let mut terminfo = None;
    if cfg!(unix) {
        terminfo = write_terminfo(platform).ok();
        environment.set("SHELL", &shell);
        environment.set("PWD", &directory);
    }
    prepare(&mut environment, terminfo.as_deref());
    // After those of another pane, that the app was started from, are gone.
    variables.into_iter().for_each(|(name, value)| environment.set(name, value));
    let scripts = Scripts {
        integration,
        support: platform.folders().make(Folder::Support).ok(),
        home: platform.is_isolated().then(|| platform.folders().path(Folder::Home).to_owned()),
    };
    let command = match asked.filter(|_| program.is_none()) {
        Some(asked) => asked::command(asked, environment, &directory, &scripts)?,
        None => scripts.command(Shell::login(shell), environment),
    };
    Ok(command.directory(directory))
}

#[cfg(unix)]
fn shell(asked: Option<&OsStr>, environment: &Environment) -> PathBuf {
    let standard: &[&str] = if cfg!(target_os = "macos") {
        &["/bin/zsh", "/bin/bash", "/bin/sh"]
    } else {
        &["/bin/bash", "/usr/bin/bash", "/bin/sh"]
    };
    let asked = asked.or(environment.get("SHELL"));
    let asked = asked.map(PathBuf::from).filter(|path| path.is_absolute());
    let known = asked.into_iter().chain(standard.iter().map(PathBuf::from));
    let mut known = known.filter(|path| path.is_file());
    known.next().unwrap_or_else(|| PathBuf::from("/bin/sh"))
}

/// Windows has no setting for a person's shell: PowerShell 7 for who
/// installed it, else the one every Windows has. `SHELL` there is Git's or
/// MSYS's word, for their own programs.
#[cfg(windows)]
fn shell(asked: Option<&OsStr>, environment: &Environment) -> PathBuf {
    use overterm_platform::process::find_program;
    let within = |name: &str, rest: &str| {
        let path = Path::new(environment.get(name)?).join(rest);
        path.is_file().then_some(path)
    };
    asked
        .and_then(|asked| {
            let path = Path::new(asked);
            let whole = (path.is_absolute() && path.is_file()).then(|| path.to_owned());
            whole.or_else(|| find_program(asked.to_str()?, environment))
        })
        .or_else(|| find_program("pwsh", environment))
        .or_else(|| within("ProgramFiles", r"PowerShell\7\pwsh.exe"))
        .or_else(|| within("SystemRoot", r"System32\WindowsPowerShell\v1.0\powershell.exe"))
        .or_else(|| within("ComSpec", ""))
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows\System32\cmd.exe"))
}

fn prepare(environment: &mut Environment, terminfo: Option<&Path>) {
    // What the terminal the app itself was started from said of itself.
    environment.retain(|name, _| {
        let name = name.to_string_lossy();
        !name.starts_with("GHOSTTY_")
            && !name.starts_with("ITERM_")
            && !name.starts_with("OVERTERM_")
            && !matches!(
                &*name,
                "TERMINFO"
                    | "TERM_SESSION_ID"
                    | "VTE_VERSION"
                    | "WT_SESSION"
                    | "WT_PROFILE_ID"
                    | "COLUMNS"
                    | "LINES"
            )
    });
    match terminfo {
        Some(folder) => {
            environment.set("TERM", TERM);
            environment.set("TERMINFO", folder);
        }
        None => environment.set("TERM", "xterm-256color"),
    }
    environment.set("COLORTERM", "truecolor");
    environment.set("TERM_PROGRAM", NAME);
    environment.set("TERM_PROGRAM_VERSION", VERSION);
    // An app started from the Finder is told no language, and a shell without
    // one takes every letter outside ASCII for bytes.
    let told = ["LC_ALL", "LC_CTYPE", "LANG"].iter().any(|name| environment.get(name).is_some());
    if !told && !cfg!(windows) {
        environment.set("LC_CTYPE", if cfg!(target_os = "macos") { "UTF-8" } else { "C.UTF-8" });
    }
}

/// Puts the description where a shell can be sent to read it. Folders are by
/// the name's first letter, which macOS writes as its code.
fn write_terminfo(platform: &Platform) -> io::Result<PathBuf> {
    let root = platform.folders().make(Folder::Support)?.join("terminfo");
    for letter in ["78", "x"] {
        write_whole(&root.join(letter), TERM, TERMINFO)?;
    }
    Ok(root)
}

#[cfg(test)]
mod tests {
    use super::*;
    use overterm_platform::App;

    #[test]
    fn a_shell_is_told_what_terminal_it_is_in_and_not_what_started_the_app() {
        let mut environment = Environment::empty()
            .with("GHOSTTY_RESOURCES_DIR", "/theirs")
            .with("TERM_PROGRAM", "Another")
            .with("COLUMNS", "80")
            .with("OVERTERM_ISOLATED", "1")
            .with("PATH", "/bin");
        prepare(&mut environment, Some(Path::new("/info")));
        let get = |name: &str| environment.get(name).and_then(OsStr::to_str);
        assert_eq!(get("TERM"), Some("xterm-ghostty"));
        assert_eq!(get("TERMINFO"), Some("/info"));
        assert_eq!((get("TERM_PROGRAM"), get("COLORTERM")), (Some("ghostty"), Some("truecolor")));
        assert_eq!(get("PATH"), Some("/bin"));
        assert_eq!(get("LC_CTYPE").is_some_and(|value| value.ends_with("UTF-8")), cfg!(unix));
        for gone in ["GHOSTTY_RESOURCES_DIR", "COLUMNS", "OVERTERM_ISOLATED"] {
            assert_eq!(get(gone), None);
        }
        // Without the description, a terminal everything knows.
        let mut environment = Environment::empty().with("LANG", "tr_TR.UTF-8");
        prepare(&mut environment, None);
        assert_eq!(environment.get("TERM"), Some(OsStr::new("xterm-256color")));
        assert_eq!(environment.get("LC_CTYPE"), None);
    }

    #[test]
    fn the_description_is_written_once_and_whole() {
        let platform = Platform::isolated(App::OVERTERM).unwrap();
        let root = write_terminfo(&platform).unwrap();
        for letter in ["78", "x"] {
            assert_eq!(std::fs::read(root.join(letter).join(TERM)).unwrap(), TERMINFO);
            assert_eq!(std::fs::read_dir(root.join(letter)).unwrap().count(), 1);
        }
        assert_eq!(write_terminfo(&platform).unwrap(), root);
    }

    #[cfg(unix)]
    #[test]
    fn the_shell_is_the_persons_when_it_is_there() {
        let shell = |asked| shell(asked, &Environment::empty().with("SHELL", "/nowhere/zsh"));
        assert_eq!(shell(Some(OsStr::new("/bin/sh"))), Path::new("/bin/sh"));
        for wrong in [None, Some(OsStr::new("zsh")), Some(OsStr::new("/nowhere/fish"))] {
            assert!(shell(wrong).is_file());
        }
    }

    #[cfg(windows)]
    #[test]
    fn the_shell_is_the_newest_powershell_there_is_unless_another_is_asked_for() {
        let folder = Platform::isolated(App::OVERTERM).unwrap();
        let folder = folder.folders().make(Folder::Support).unwrap();
        let root = std::env::var_os("SystemRoot").unwrap();
        let system = Path::new(&root).join("System32");
        let environment = Environment::empty()
            .with("SystemRoot", &root)
            .with("Path", &system)
            .with("ProgramFiles", &folder)
            .with("SHELL", "/usr/bin/bash");
        let name = |asked: Option<&str>, environment: &Environment| {
            let shell = shell(asked.map(OsStr::new), environment);
            assert!(shell.is_file(), "{}", shell.display());
            shell.file_name().unwrap().to_ascii_lowercase()
        };
        assert_eq!(name(None, &environment), "powershell.exe");
        assert_eq!(name(Some("cmd"), &environment), "cmd.exe");
        assert_eq!(name(Some(r"C:\nowhere\fish.exe"), &environment), "powershell.exe");
        std::fs::create_dir_all(folder.join(r"PowerShell\7")).unwrap();
        std::fs::write(folder.join(r"PowerShell\7\pwsh.exe"), "").unwrap();
        assert_eq!(name(None, &environment), "pwsh.exe");
    }
}
