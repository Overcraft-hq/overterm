//! The person's shell: which program, and what it finds in its environment.

use overterm_platform::process::{Command, Environment};
use overterm_platform::{Folder, Platform};
use std::ffi::OsStr;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

/// What Ghostty calls itself to programs. They know it by this name, and the
/// terminal is its core's: the Swift app says the same.
const NAME: &str = "ghostty";
const VERSION: &str = "1.4.0";
pub(crate) const TERM: &str = "xterm-ghostty";

/// The description of the terminal that programs look `TERM` up in: Ghostty's
/// own (MIT, as all we use of it), compiled by its build.
const TERMINFO: &[u8] = include_bytes!("../terminfo/xterm-ghostty");

/// A login shell, as a person's terminal starts one, in `directory` or at home.
/// Blocks: it reads the disk.
pub fn login_shell(platform: &Platform, directory: Option<PathBuf>) -> Command {
    let home = platform.folders().path(Folder::Home).to_owned();
    let mut environment = platform.environment();
    let shell = shell(environment.get("SHELL"));
    let terminfo = write_terminfo(platform);
    prepare(&mut environment, terminfo.ok().as_deref());
    environment.set("SHELL", &shell);
    let directory = directory.filter(|folder| folder.is_dir()).unwrap_or(home);
    environment.set("PWD", &directory);
    let name = shell.file_name().unwrap_or(OsStr::new("sh")).to_owned();
    // A dash before its name is how a shell is told it is a login's.
    let mut login = std::ffi::OsString::from("-");
    login.push(name);
    Command::new(shell, environment).named(login).directory(directory)
}

fn shell(asked: Option<&OsStr>) -> PathBuf {
    let standard: &[&str] = if cfg!(target_os = "macos") {
        &["/bin/zsh", "/bin/bash", "/bin/sh"]
    } else {
        &["/bin/bash", "/usr/bin/bash", "/bin/sh"]
    };
    let asked = asked.map(PathBuf::from).filter(|path| path.is_absolute());
    let known = asked.into_iter().chain(standard.iter().map(PathBuf::from));
    let mut known = known.filter(|path| path.is_file());
    known.next().unwrap_or_else(|| PathBuf::from("/bin/sh"))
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
                "TERMINFO" | "TERM_SESSION_ID" | "VTE_VERSION" | "WT_SESSION" | "COLUMNS" | "LINES"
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
    if !told {
        environment.set("LC_CTYPE", if cfg!(target_os = "macos") { "UTF-8" } else { "C.UTF-8" });
    }
}

/// Puts the description where a shell can be sent to read it. Folders are by
/// the name's first letter, which macOS writes as its code.
fn write_terminfo(platform: &Platform) -> io::Result<PathBuf> {
    let root = platform.folders().make(Folder::Support)?.join("terminfo");
    for letter in ["78", "x"] {
        let folder = root.join(letter);
        let file = folder.join(TERM);
        if std::fs::read(&file).is_ok_and(|bytes| bytes == TERMINFO) {
            continue;
        }
        std::fs::create_dir_all(&folder)?;
        // Whole at once: a shell of another window may be reading it.
        let part = folder.join(format!(".{TERM}.{}", std::process::id()));
        let mut out = std::fs::File::create(&part)?;
        out.write_all(TERMINFO)?;
        drop(out);
        std::fs::rename(&part, &file)?;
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
        assert!(get("LC_CTYPE").is_some_and(|value| value.ends_with("UTF-8")));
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
        assert_eq!(shell(Some(OsStr::new("/bin/sh"))), Path::new("/bin/sh"));
        for wrong in [None, Some(OsStr::new("zsh")), Some(OsStr::new("/nowhere/fish"))] {
            assert!(shell(wrong).is_file());
        }
    }
}
