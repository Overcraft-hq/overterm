//! An `overterm://` link, read (Swift's `OvertermLink`). Any page, message or document can
//! hold one, so it is a stranger's text: a link goes to a place or opens a sheet, and never
//! starts, types or changes anything. Whatever isn't exactly one of these is no link:
//!
//! ```text
//! overterm://tab?id=<its id>   overterm://tab?name=<its name>   (or both)
//! overterm://open?path=<a folder's whole path>
//! overterm://settings          overterm://settings/<a key or a section>
//! overterm://review?repo=<owner>/<name>&number=<n>
//! overterm://new-task          New Task's sheet
//! overterm://attention         the tab that needs you
//! ```
//!
//! The last two and `open` are what the Mac's Shortcuts do by actions of Overterm's own,
//! which only Swift can have.

use std::collections::HashMap;
use std::fmt;

use overterm_settings::visible;

pub const SCHEME: &str = "overterm";
/// A longer one isn't read.
pub const LONGEST: usize = 2048;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    /// By its id where that is a tab's of this run, else by its name.
    Tab {
        id: Option<String>,
        name: Option<String>,
    },
    Folder(String),
    /// None: the settings as they were.
    Setting(Option<String>),
    Review {
        repository: String,
        number: u32,
    },
    NewTask,
    Attention,
}

/// Why it is none, for the person. It never repeats what the link says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    Malformed,
    Unknown,
    Parameter(&'static str),
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Malformed => f.write_str("It isn’t written as an Overterm link is."),
            Self::Unknown => f.write_str("Overterm has no link of that kind."),
            Self::Parameter(name) => write!(f, "Its “{name}” is missing or can’t be used."),
        }
    }
}

/// Whether it is for Overterm at all.
pub fn is_one(text: &str) -> bool {
    let scheme = text.split_once(':').map(|it| it.0);
    scheme.is_some_and(|it| it.eq_ignore_ascii_case(SCHEME))
}

impl Link {
    /// On this computer, whose folders are written as its system does.
    pub fn read(text: &str) -> Result<Self, Problem> {
        Self::on(text, cfg!(windows))
    }

    fn on(text: &str, is_windows: bool) -> Result<Self, Problem> {
        let is_plain = text.len() <= LONGEST && text.bytes().all(|it| it.is_ascii_graphic());
        if !is_plain || !is_one(text) || text.contains('#') {
            return Err(Problem::Malformed);
        }
        let rest = text[SCHEME.len() + 1..].strip_prefix("//").ok_or(Problem::Malformed)?;
        let (place, query) = match rest.split_once('?') {
            Some((place, query)) => (place, Some(query)),
            None => (rest, None),
        };
        let (kind, path) = place.split_once('/').unwrap_or((place, ""));
        // Nobody's name, password or port.
        if kind.is_empty() || kind.contains(['@', ':']) {
            return Err(Problem::Malformed);
        }
        let only = |known: &'static [&'static str]| match path {
            "" => parameters(query, known),
            _ => Err(Problem::Malformed),
        };
        match kind.to_ascii_lowercase().as_str() {
            "tab" => {
                let mut given = only(&["id", "name"])?;
                let (id, name) = (given.remove("id"), given.remove("name"));
                let is_id =
                    |it: &String| it.len() <= 80 && it.bytes().all(|it| is_word(it) || it == b'-');
                match (&id, &name) {
                    (Some(id), _) if !is_id(id) => Err(Problem::Parameter("id")),
                    (None, None) => Err(Problem::Parameter("name")),
                    _ => Ok(Self::Tab { id, name }),
                }
            }
            "open" => {
                let folder = only(&["path"])?.remove("path");
                let folder = folder.and_then(|it| folder_of(&it, is_windows));
                folder.map(Self::Folder).ok_or(Problem::Parameter("path"))
            }
            "settings" => match (path, query) {
                (_, Some(_)) => Err(Problem::Malformed),
                ("", None) => Ok(Self::Setting(None)),
                (key, None) => {
                    let is_key = key.len() <= 80 && key.bytes().all(|it| is_word(it) || it == b'.');
                    is_key
                        .then(|| Self::Setting(Some(key.to_owned())))
                        .ok_or(Problem::Parameter("setting"))
                }
            },
            "review" => {
                let mut given = only(&["repo", "number"])?;
                let repository = given.remove("repo").filter(|it| is_repository(it));
                let repository = repository.ok_or(Problem::Parameter("repo"))?;
                let digits = given.remove("number").unwrap_or_default();
                let is_number =
                    (1..=9).contains(&digits.len()) && digits.bytes().all(|it| it.is_ascii_digit());
                let number = digits.parse().ok().filter(|it| is_number && *it > 0);
                let number = number.ok_or(Problem::Parameter("number"))?;
                Ok(Self::Review { repository, number })
            }
            "new-task" => only(&[]).map(|_| Self::NewTask),
            "attention" => only(&[]).map(|_| Self::Attention),
            _ => Err(Problem::Unknown),
        }
    }

    /// The link to a tab: by its id while this run of Overterm lasts, by its name after.
    pub fn to_tab(id: &str, name: &str) -> String {
        let id = format!("{SCHEME}://tab?id={id}");
        match is_showable(name) && name.len() <= 200 {
            true => format!("{id}&name={}", quoted(name)),
            false => id,
        }
    }
}

/// Each once, each one that this kind takes, and each fit to be shown.
fn parameters(
    query: Option<&str>,
    known: &[&'static str],
) -> Result<HashMap<&'static str, String>, Problem> {
    let mut given = HashMap::new();
    for one in query.into_iter().flat_map(|it| it.split('&')) {
        let (name, value) = one.split_once('=').map_or((one, None), |it| (it.0, Some(it.1)));
        let name = known.iter().find(|it| **it == name).ok_or(Problem::Malformed)?;
        let value = value.ok_or(Problem::Parameter(name))?;
        let value = unquoted(value).ok_or(Problem::Malformed)?;
        let value = String::from_utf8(value).ok().filter(|it| is_showable(it));
        if given.insert(*name, value.ok_or(Problem::Parameter(name))?).is_some() {
            return Err(Problem::Malformed);
        }
    }
    Ok(given)
}

/// None for half an escape.
fn unquoted(text: &str) -> Option<Vec<u8>> {
    let mut bytes = text.bytes();
    let mut plain = Vec::new();
    while let Some(byte) = bytes.next() {
        let digit = |it: Option<u8>| char::from(it?).to_digit(16);
        plain.push(match byte {
            b'%' => u8::try_from(digit(bytes.next())? * 16 + digit(bytes.next())?).ok()?,
            byte => byte,
        });
    }
    Some(plain)
}

fn quoted(text: &str) -> String {
    let one = |it: u8| match it {
        _ if is_word(it) || b"-.~".contains(&it) => char::from(it).to_string(),
        _ => format!("%{it:02X}"),
    };
    text.bytes().map(one).collect()
}

/// Whether a question can show it as it is: nothing hides in it or turns what is around it.
pub fn is_showable(text: &str) -> bool {
    let is_private = |it: char| {
        let code = u32::from(it);
        matches!(code, 0xE000..=0xF8FF | 0xF_0000.. | 0xFDD0..=0xFDEF) || code & 0xFFFE == 0xFFFE
    };
    !text.trim().is_empty()
        && !text.contains(['\n', '\t'])
        && !text.contains(is_private)
        && visible::displayed(text) == text
}

/// A folder as a link may name one, on this computer: also for what one turns out to be.
pub fn folder(path: &str) -> Option<String> {
    folder_of(path, cfg!(windows)).filter(|it| is_showable(it))
}

/// A folder of this computer by its whole path, plainly written. One that is a server's is
/// none: looking at it already says to that server who looks.
fn folder_of(path: &str, is_windows: bool) -> Option<String> {
    let is_end = |it: char| it == '/' || is_windows && it == '\\';
    if path.len() > 1024 {
        return None;
    }
    let (root, rest) = match is_windows {
        true => {
            let (drive, rest) = path.split_at_checked(3)?;
            let bytes = drive.as_bytes();
            let is_drive = bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
            (is_drive && drive.ends_with(is_end)).then_some((drive, rest))?
        }
        false => ("/", path.strip_prefix('/')?),
    };
    let rest = rest.trim_end_matches(is_end);
    let mut parts = rest.split(is_end);
    // Windows drops a dot and a blank at the end, and has streams behind a colon.
    let is_part = |it: &str| {
        let is_other = is_windows && (it.contains(':') || it.ends_with(['.', ' ']));
        !it.is_empty() && it != "." && it != ".." && !is_other
    };
    let mounts = ["net", "network"];
    let first = rest.split(is_end).next().unwrap_or_default().to_ascii_lowercase();
    let is_mounted = !is_windows && mounts.contains(&first.as_str());
    (parts.all(is_part) && !is_mounted).then(|| format!("{root}{rest}"))
}

/// GitHub's own rule for an owner and a repository's name.
fn is_repository(text: &str) -> bool {
    let Some((owner, name)) = text.split_once('/') else { return false };
    let is_owner = |it: u8| it.is_ascii_alphanumeric() || it == b'-';
    (1..=39).contains(&owner.len())
        && (1..=100).contains(&name.len())
        && owner.bytes().all(is_owner)
        && !owner.starts_with('-')
        && name.bytes().all(|it| is_word(it) || it == b'-' || it == b'.')
        && name != "."
        && name != ".."
}

fn is_word(it: u8) -> bool {
    it.is_ascii_alphanumeric() || it == b'_'
}

#[cfg(test)]
mod tests;
