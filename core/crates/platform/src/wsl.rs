//! Linux on Windows (WSL): which distributions there are, what starts a shell
//! in one, and what a file is called on the other side.
//!
//! Text in and text out, so that all of it is checked on every system. None of
//! it has met a real WSL yet: what is here follows its documentation.
//!
//! **Where WSL isn't installed `wsl.exe` is there all the same**, and offers
//! to install it, whatever it was asked. So [`list`] is only to be run where
//! something says that it is installed.

use std::path::Path;

use crate::process::{Command, Environment};

/// A Linux that is installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Distribution {
    pub name: String,
    /// What `wsl.exe` starts when it isn't told which.
    pub is_default: bool,
    /// WSL 1 has no kernel of its own, and sees Windows' files directly.
    pub version: u8,
}

/// Asks which there are; [`distributions`] reads the answer.
pub fn list(wsl: &Path, environment: Environment) -> Command {
    Command::new(wsl, environment.with("WSL_UTF8", "1")).args(["--list", "--verbose"])
}

/// Reads the answer: a mark for the default or a blank, a name, a state and a version to
/// a line. The heading, the states and what it says when there is none are in
/// the person's language, and are not looked at.
pub fn distributions(answer: &[u8]) -> Vec<Distribution> {
    let line = |line: &str| {
        // A sentence begins at the margin.
        let (is_default, rest) = match line.strip_prefix("* ") {
            Some(rest) => (true, rest),
            None => (false, line.strip_prefix("  ")?),
        };
        let mut words = rest.split_whitespace();
        let (name, version) = (words.next()?, words.next_back()?);
        // A name, a state and a version at least; the heading's last word is
        // no number.
        words.next()?;
        let version = version.parse().ok().filter(|version| matches!(version, 1 | 2))?;
        is_name(name).then(|| Distribution { name: name.to_owned(), is_default, version })
    };
    text(answer).lines().filter_map(line).collect()
}

/// Before `WSL_UTF8` was known it answered in UTF-16 whoever asked.
fn text(answer: &[u8]) -> String {
    let answer = answer.strip_prefix(b"\xff\xfe").unwrap_or(answer);
    if !answer.contains(&0) {
        return String::from_utf8_lossy(answer.strip_prefix(b"\xef\xbb\xbf").unwrap_or(answer))
            .into();
    }
    let units = answer.as_chunks().0.iter().map(|pair| u16::from_le_bytes(*pair));
    char::decode_utf16(units).map(|char| char.unwrap_or(char::REPLACEMENT_CHARACTER)).collect()
}

/// What a distribution may be called: `wsl.exe` takes no other.
fn is_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('-')
        && name.chars().all(|char| char.is_ascii_alphanumeric() || "._-".contains(char))
}

/// The person's shell in `distribution`, a login's, in `folder` (as Linux
/// names it) or at home. `None` for a name none can have, or a folder that
/// isn't a whole path: it could be read as an option.
///
/// Of `environment` Linux is given only what says which terminal it is in.
pub fn shell(
    wsl: &Path,
    environment: Environment,
    distribution: &str,
    folder: Option<&str>,
) -> Option<Command> {
    let folder = folder.unwrap_or("~");
    if !is_name(distribution) || !(folder == "~" || folder.starts_with('/')) {
        return None;
    }
    let mut shared = String::from("COLORTERM:TERM_PROGRAM:TERM_PROGRAM_VERSION");
    if let Some(theirs) = environment.get("WSLENV").and_then(|theirs| theirs.to_str()) {
        shared = format!("{theirs}:{shared}");
    }
    let command = Command::new(wsl, environment.with("WSLENV", shared));
    Some(command.args(["--distribution", distribution, "--cd", folder]))
}

/// Where a file of Windows' is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// In a distribution, under this path of its own.
    In { distribution: String, path: String },
    /// On a drive, which every distribution has under this path unless its
    /// `/etc/wsl.conf` says otherwise.
    Drive(String),
}

/// What Linux calls `path`, a whole path as Windows writes it. `None` for a
/// part of one, and for another machine's.
pub fn place(path: &str) -> Option<Place> {
    let path = path.replace('/', r"\");
    let path = match path.strip_prefix(r"\\?\UNC\") {
        Some(rest) => format!(r"\\{rest}"),
        None => path.strip_prefix(r"\\?\").unwrap_or(&path).to_owned(),
    };
    let rest_of = |rest: &str| rest.trim_end_matches('\\').replace('\\', "/");
    if let Some(shared) = path.strip_prefix(r"\\") {
        let (server, rest) = shared.split_once('\\')?;
        if !["wsl$", "wsl.localhost"].iter().any(|name| server.eq_ignore_ascii_case(name)) {
            return None;
        }
        let (name, rest) = rest.split_once('\\').unwrap_or((rest, ""));
        let path = format!("/{}", rest_of(rest));
        return is_name(name).then(|| Place::In { distribution: name.to_owned(), path });
    }
    let mut chars = path.chars();
    let drive = chars.next().filter(char::is_ascii_alphabetic)?.to_ascii_lowercase();
    let rest = chars.as_str().strip_prefix(r":\")?;
    let rest = rest_of(rest);
    let slash = if rest.is_empty() { "" } else { "/" };
    Some(Place::Drive(format!("/mnt/{drive}{slash}{rest}")))
}

/// What Windows calls `path`, a whole path in `distribution`. `None` for a
/// part of one, and where a name in it has what no name can have on Windows.
pub fn from_linux(distribution: &str, path: &str) -> Option<String> {
    let rest = path.strip_prefix('/')?.trim_end_matches('/');
    let unnamed = |char: char| r#"<>:"|?*\"#.contains(char) || char.is_control();
    if !is_name(distribution) || rest.contains(unnamed) {
        return None;
    }
    let rest = rest.replace('/', r"\");
    if let Some(on_drive) = rest.strip_prefix(r"mnt\") {
        let (drive, rest) = on_drive.split_once('\\').unwrap_or((on_drive, ""));
        if drive.len() == 1 && drive.chars().all(|char| char.is_ascii_lowercase()) {
            return Some(format!(r"{}:\{rest}", drive.to_ascii_uppercase()));
        }
    }
    Some(format!(r"\\wsl.localhost\{distribution}\{rest}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(answer: &[u8]) -> Vec<(String, bool, u8)> {
        let all = distributions(answer).into_iter();
        all.map(|one| (one.name, one.is_default, one.version)).collect()
    }

    #[test]
    fn distributions_are_read_in_any_language_and_either_encoding() {
        let english = "  NAME                   STATE           VERSION\r\n\
                       * Ubuntu-24.04           Running         2\r\n\
                       \x20 docker-desktop         Stopped         2\r\n\
                       \x20 old                    Stopped         1\r\n";
        let turkish =
            "  AD              DURUM           SÜRÜM\r\n* Debian          Çalışıyor yine 2\r\n";
        let three = [("Ubuntu-24.04", true, 2), ("docker-desktop", false, 2), ("old", false, 1)];
        let three = three.map(|(name, default, version)| (name.to_owned(), default, version));
        assert_eq!(found(english.as_bytes()), three);
        let wide =
            |text: &str| -> Vec<u8> { text.encode_utf16().flat_map(u16::to_le_bytes).collect() };
        assert_eq!(found(&wide(english)), three);
        assert_eq!(found(&[b"\xff\xfe".to_vec(), wide(english)].concat()), three);
        assert_eq!(found(turkish.as_bytes()), [("Debian".to_owned(), true, 2)]);
    }

    #[test]
    fn an_answer_without_any_has_none() {
        let none = "Windows Subsystem for Linux has no installed distributions.\r\n\
                    You can resolve this by installing one: https://aka.ms/wslstore 2\r\n";
        for answer in [none.as_bytes(), b"", b"\0", b"* 2", b"* a;b Running 2"] {
            assert_eq!(found(answer), []);
        }
    }

    #[test]
    fn a_shell_is_started_in_a_folder_of_its_own_side() {
        let wsl = Path::new(r"C:\Windows\System32\wsl.exe");
        let start = |name, folder| {
            let environment = Environment::empty().with("WSLENV", "MINE/p");
            shell(wsl, environment, name, folder)
        };
        let command = start("Ubuntu", Some("/home/a b")).expect("a command");
        let shared = command.environment.get("WSLENV").and_then(|value| value.to_str());
        assert_eq!(shared, Some("MINE/p:COLORTERM:TERM_PROGRAM:TERM_PROGRAM_VERSION"));
        assert_eq!(command.arguments.len(), 4);
        assert!(start("Ubuntu", None).is_some());
        for (name, folder) in
            [("Ubuntu", "home"), ("--exec", "/"), ("a b", "/"), ("", "/"), ("Ubuntu", "--user")]
        {
            assert!(start(name, Some(folder)).is_none(), "{name} {folder}");
        }
    }

    #[test]
    fn a_file_has_a_name_on_either_side() {
        let within = |name: &str, path: &str| {
            Some(Place::In { distribution: name.to_owned(), path: path.to_owned() })
        };
        let drive = |path: &str| Some(Place::Drive(path.to_owned()));
        for (windows, linux) in [
            (r"C:\Users\a b\ş", drive("/mnt/c/Users/a b/ş")),
            (r"d:\", drive("/mnt/d")),
            (r"\\?\C:\x\", drive("/mnt/c/x")),
            (r"\\wsl$\Ubuntu\home\a", within("Ubuntu", "/home/a")),
            (r"\\WSL.localhost\Ubuntu-24.04", within("Ubuntu-24.04", "/")),
            (r"\\?\UNC\wsl.localhost\Debian\tmp\", within("Debian", "/tmp")),
            ("//wsl.localhost/Debian/tmp", within("Debian", "/tmp")),
            (r"\\server\share\x", None),
            (r"C:x", None),
            (r"x\y", None),
            (r"\\wsl$\a b\x", None),
            ("", None),
        ] {
            assert_eq!(place(windows), linux, "{windows}");
        }
        for (linux, windows) in [
            ("/home/a b/ş", Some(r"\\wsl.localhost\Ubuntu\home\a b\ş")),
            ("/", Some(r"\\wsl.localhost\Ubuntu\")),
            ("/mnt/c/Users/", Some(r"C:\Users")),
            ("/mnt/d", Some(r"D:\")),
            ("/mnt/wsl/x", Some(r"\\wsl.localhost\Ubuntu\mnt\wsl\x")),
            ("home", None),
            ("/a:b", None),
            (r"/a\b", None),
        ] {
            assert_eq!(from_linux("Ubuntu", linux).as_deref(), windows, "{linux}");
        }
        assert_eq!(from_linux(r"a\b", "/"), None);
    }
}
