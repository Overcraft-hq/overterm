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

/// `shell` as a login's, with its script if it is given one. `support` is
/// where the scripts are written, `home` an isolated run's own.
pub(crate) fn command(
    shell: PathBuf,
    mut environment: Environment,
    integration: Integration,
    support: io::Result<PathBuf>,
    home: Option<&Path>,
) -> Command {
    if cfg!(windows) {
        return on_windows(shell, environment, integration, support, home);
    }
    let name = shell.file_name().unwrap_or(OsStr::new("sh")).to_owned();
    let kind = integration.kind(&name);
    let given = kind.zip(support.ok()).and_then(|(kind, support)| {
        environment.set(FEATURES, integration.said());
        let given = give(kind, &mut environment, &support.join("shell-integration"));
        if given.is_none() {
            environment = environment.clone().without(FEATURES);
        }
        given
    });
    if let Some(Given::Arguments(arguments)) = given {
        return Command::new(shell, environment).named(name).args(arguments);
    }
    // A dash before its name is how a shell is told it is a login's.
    let mut login = OsString::from("-");
    login.push(name);
    Command::new(shell, environment).named(login)
}

/// PowerShell has a script there, and other shells none. An isolated run's has
/// `profile.ps1` of its own home and not the person's, which PowerShell finds
/// by the registry, whatever home it is told of.
fn on_windows(
    shell: PathBuf,
    mut environment: Environment,
    integration: Integration,
    support: io::Result<PathBuf>,
    home: Option<&Path>,
) -> Command {
    let name = shell.file_stem().unwrap_or_default();
    if !(name.eq_ignore_ascii_case("pwsh") || name.eq_ignore_ascii_case("powershell")) {
        return Command::new(shell, environment);
    }
    let support = support.ok().filter(|_| integration.shell != ShellIntegration::None);
    let script = support.and_then(|support| {
        let folder = support.join("shell-integration").join("powershell");
        write_whole(&folder, "overterm.ps1", POWERSHELL.as_bytes()).ok()
    });
    if script.is_some() {
        environment.set(FEATURES, integration.said());
    }
    // It begins with its makers' name otherwise.
    let mut arguments = vec!["-NoLogo"];
    let mut run = Vec::new();
    if let Some(home) = home {
        arguments.push("-NoProfile");
        let profile = home.join("profile.ps1");
        run.extend(profile.is_file().then(|| format!(". {}", read(&profile))));
    }
    run.extend(script.map(|script| format!("if ({ALLOWED}) {{ & {} }}", read(&script))));
    let command = Command::new(shell, environment).args(arguments);
    if run.is_empty() {
        return command;
    }
    // The last: all that comes after it is the command.
    command.args(["-NoExit".to_owned(), "-Command".to_owned(), run.join("; ")])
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

enum Given {
    /// By the environment alone: it stays a login shell.
    Environment,
    /// By arguments, to a shell that isn't told it is a login's.
    Arguments(Vec<OsString>),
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
            Some(Given::Arguments(vec!["--rcfile".into(), file.into()]))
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
    fn a_shell_whose_script_cannot_be_written_starts_plain() {
        let nowhere = || Err(io::Error::other("full"));
        let command = command("/bin/bash".into(), Environment::empty(), ALL, nowhere(), None);
        let said = format!("{command:?}");
        assert!(!said.contains("rcfile") && !said.contains(FEATURES), "{said}");
    }
}
