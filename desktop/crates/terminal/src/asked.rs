//! What the configuration's `command` and `initial-command` start, in place of
//! the person's shell.
//!
//! A line without a sign that means something to the system's shell names a
//! program and its arguments, which are started as they are: the shell would
//! do the same. Any other goes to it: `/bin/sh -c`, on Windows `cmd /c`.
//! `shell:` always does, `direct:` never.

#[cfg(unix)]
use crate::integration::Given;
use crate::integration::{Scripts, Shell};
use ghostty_config::Command as Asked;
use overterm_platform::process::{Command, Environment, find_program};
use std::path::{Path, PathBuf};

/// To be started in `directory`. An error is a sentence without its full stop.
pub(crate) fn command(
    asked: &Asked,
    environment: Environment,
    directory: &Path,
    scripts: &Scripts,
) -> Result<Command, String> {
    let shell = match asked {
        Asked::Direct(words) => {
            let (name, arguments) = words.split_first().ok_or("it names no program")?;
            Shell::with(find(name, directory, &environment)?, arguments.to_vec())
        }
        Asked::Shell(line) => return Ok(by_shell(line, environment, scripts)),
        Asked::Line(line) => match plain(line).filter(|(name, _)| !is_shells(name, &environment)) {
            Some((name, rest)) => {
                Shell::with_line(find(name, directory, &environment)?, rest.trim())
            }
            None => return Ok(by_shell(line, environment, scripts)),
        },
    };
    Ok(scripts.command(shell, environment))
}

fn find(name: &str, directory: &Path, environment: &Environment) -> Result<PathBuf, String> {
    let (found, nowhere) = if Path::new(name).components().count() == 1 {
        (find_program(name, environment), "is not in PATH")
    } else {
        (program(&directory.join(name)), "is not there")
    };
    found.ok_or_else(|| format!("{name}, the command of the configuration, {nowhere}"))
}

/// The program of this path, which on Windows may lack its ending.
fn program(path: &Path) -> Option<PathBuf> {
    let mut path = path.to_owned();
    let ends = path.extension().is_some_and(|ending| ending.eq_ignore_ascii_case("exe"));
    if cfg!(windows) && !ends {
        path.as_mut_os_string().push(".exe");
    }
    path.is_file().then_some(path)
}

/// Whether it is a word of the shell's own, not a program.
#[cfg(unix)]
fn is_shells(name: &str, _: &Environment) -> bool {
    [".", "command", "eval", "exec"].contains(&name)
}

/// Whether it is a script in `PATH`, as npm makes for what it installs: only
/// `cmd` runs those.
#[cfg(windows)]
fn is_shells(name: &str, environment: &Environment) -> bool {
    let path = environment.get("PATH").unwrap_or_default();
    Path::new(name).components().count() == 1
        && find_program(name, environment).is_none()
        && std::env::split_paths(path).filter(|folder| folder.is_absolute()).any(|folder| {
            [".cmd", ".bat"].iter().any(|ending| folder.join(format!("{name}{ending}")).is_file())
        })
}

/// The program a line names and the rest of it, unless a shell must read it.
#[cfg(unix)]
fn plain(line: &str) -> Option<(&str, &str)> {
    let known = |char: char| char.is_alphanumeric() || " \t/._-+=:,@%".contains(char);
    let (name, rest) = line.split_once([' ', '\t']).unwrap_or((line, ""));
    // `NAME=value program` is the shell's to read.
    (line.chars().all(known) && !name.contains('=')).then_some((name, rest))
}

/// Quotes are not for the shell here: a program takes its line apart itself.
/// Nor are spaces in the path of a program that nobody put quotes around.
#[cfg(windows)]
fn plain(line: &str) -> Option<(&str, &str)> {
    let quoted = line.strip_prefix('"').and_then(|line| line.split_once('"'));
    let (name, rest) = quoted.unwrap_or_else(|| {
        let mut ends = line.match_indices([' ', '\t']).map(|(at, _)| at).chain([line.len()]);
        let first = ends.clone().next().unwrap_or_default();
        let known = |at: &usize| program(Path::new(&line[..*at])).is_some();
        let path = Path::new(line).is_absolute().then(|| ends.find(known)).flatten();
        line.split_at(path.unwrap_or(first))
    });
    let is_script = Path::new(name).extension().is_some_and(|ending| {
        ending.eq_ignore_ascii_case("cmd") || ending.eq_ignore_ascii_case("bat")
    });
    (!is_script && !line.contains(['&', '|', '<', '>', '^', '%'])).then_some((name, rest))
}

#[cfg(unix)]
fn by_shell(line: &str, mut environment: Environment, scripts: &Scripts) -> Command {
    let mut line = line.to_owned();
    if let Some((name, rest)) = plain(&line) {
        let shell = Shell::with_line(name.into(), rest);
        if let Some(Given::Arguments(arguments)) = scripts.give(&shell, &mut environment) {
            let quoted = |text: String| format!(" '{}'", text.replace('\'', r"'\''"));
            line = name.to_owned() + &arguments.into_iter().map(quoted).collect::<String>();
        } else if shell.login && cfg!(target_os = "macos") {
            // As a terminal's shell is there. `sh` may be one that can't.
            let line = format!("exec -l {line}");
            let bash = Command::new("/bin/bash", environment);
            return bash.args(["--noprofile", "--norc", "-c", &line]);
        }
    }
    Command::new("/bin/sh", environment).args(["-c", &line])
}

/// `/d` runs nothing before it, and `/s` takes off the outer quotes and leaves
/// the others. What `cmd` starts gets no script of ours.
#[cfg(windows)]
fn by_shell(line: &str, environment: Environment, _: &Scripts) -> Command {
    let shell = environment.get("ComSpec").map(PathBuf::from).filter(|path| path.is_file());
    let shell = shell.unwrap_or_else(|| PathBuf::from(r"C:\Windows\System32\cmd.exe"));
    Command::new(shell, environment).raw(format!("/d /s /c \"{line}\""))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::integration::Integration;
    use ghostty_config::{ShellFeatures, ShellIntegration};
    use overterm_platform::{App, Folder, Platform};

    /// Programs of these names in a folder that is in PATH, and what starts
    /// for a line.
    struct Place {
        _platform: Platform,
        root: PathBuf,
        environment: Environment,
        scripts: Scripts,
    }

    impl Place {
        fn with(programs: &[&str]) -> Self {
            let platform = Platform::isolated(App::OVERTERM).unwrap();
            let root = platform.folders().make(Folder::Support).unwrap();
            for name in programs {
                let file = root.join(name);
                std::fs::create_dir_all(file.parent().unwrap()).unwrap();
                std::fs::write(&file, "").unwrap();
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt as _;
                    std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o700)).unwrap();
                }
            }
            let integration = Integration {
                shell: ShellIntegration::Detect,
                features: ShellFeatures::default(),
                blinks: true,
            };
            let scripts = Scripts { integration, support: Some(root.join("scripts")), home: None };
            let environment = Environment::empty().with("PATH", &root);
            Self { _platform: platform, root, environment, scripts }
        }

        fn starts(&self, asked: &Asked) -> Result<Command, String> {
            command(asked, self.environment.clone(), &self.root, &self.scripts)
        }

        fn line(&self, line: &str) -> Result<Command, String> {
            self.starts(&Asked::Line(line.into()))
        }
    }

    #[test]
    fn a_command_that_is_nowhere_is_told_of() {
        let place = Place::with(&[]);
        let direct = Asked::Direct(vec!["nosuch".into()]);
        for why in [place.line("nosuch -l"), place.starts(&direct)] {
            let expected = "nosuch, the command of the configuration, is not in PATH";
            assert_eq!(why.err().as_deref(), Some(expected));
        }
        let why = place.line("bin/nosuch").err().unwrap();
        assert_eq!(why, "bin/nosuch, the command of the configuration, is not there");
    }

    #[cfg(unix)]
    #[test]
    fn a_line_goes_to_the_shell_only_if_it_has_something_for_it() {
        let place = Place::with(&["tool", "bin/other"]);
        let program = |line: &str| place.line(line).unwrap().program().to_owned();
        assert_eq!(program("tool"), place.root.join("tool"));
        assert_eq!(program("tool --a=b -c 1,2 x@y:z"), place.root.join("tool"));
        assert_eq!(program("bin/other"), place.root.join("bin/other"));
        for line in [
            "tool ~/x",
            "A=1 tool",
            "tool 'a b'",
            "tool; tool",
            "tool $HOME",
            "tool *",
            "exec tool",
        ] {
            assert_eq!(program(line), Path::new("/bin/sh"), "{line}");
        }
        let shell = place.starts(&Asked::Shell("tool".into())).unwrap();
        assert_eq!(shell.program(), Path::new("/bin/sh"));
        let direct = place.starts(&Asked::Direct(vec!["tool".into(), "$HOME".into()])).unwrap();
        assert_eq!(direct.program(), place.root.join("tool"));
    }

    #[cfg(windows)]
    #[test]
    fn a_line_goes_to_cmd_only_if_it_has_something_for_it() {
        let place = Place::with(&["tool.exe", "a b/other.exe", "script.cmd"]);
        let environment = std::env::var_os("ComSpec").unwrap();
        let place = Place { environment: place.environment.with("ComSpec", environment), ..place };
        let name = |line: &str| {
            let command = place.line(line).unwrap();
            command.program().file_name().unwrap().to_ascii_lowercase().into_string().unwrap()
        };
        let whole = place.root.join(r"a b\other");
        let whole = whole.to_str().unwrap();
        for (line, expected) in [
            ("tool", "tool.exe"),
            ("tool.EXE -l 'x y' \"a b\"", "tool.exe"),
            (whole, "other.exe"),
            (&format!("{whole}.exe -l"), "other.exe"),
            (&format!("\"{whole}.exe\" -l"), "other.exe"),
            (r#""a b\other" -l"#, "other.exe"),
            ("tool %USERPROFILE%", "cmd.exe"),
            ("tool & tool", "cmd.exe"),
            ("script.cmd one", "cmd.exe"),
            ("script one", "cmd.exe"),
        ] {
            assert_eq!(name(line), expected, "{line}");
        }
        let shell = place.starts(&Asked::Shell("tool".into())).unwrap();
        assert!(shell.program().ends_with("cmd.exe"), "{}", shell.program().display());
    }
}
