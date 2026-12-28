//! What a link says, read by `overterm_links`, whose rules hold. Beside them stand two forms
//! that only this app has, and a folder of Windows, which that knows none of.
//!
//! ```text
//! overterm://new-task          New Task's sheet
//! overterm://attention         the tab that needs you
//! ```

use std::borrow::Cow;

use overterm_links::{Link, Problem, is_showable, parse};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Asked {
    For(Link),
    NewTask,
    Attention,
}

pub fn read(text: &str) -> Result<Asked, Problem> {
    read_on(text, cfg!(windows))
}

fn read_on(text: &str, is_windows: bool) -> Result<Asked, Problem> {
    let read = match is_windows {
        // A slash before the drive makes it a path that is read with every rule but Windows'
        // own. So none without a drive comes through, nor another computer's.
        true => Cow::Owned(text.replacen("?path=", "?path=/", 1)),
        false => Cow::Borrowed(text),
    };
    match parse(&read) {
        Ok(Link::Folder(path)) if is_windows => {
            let folder = path.strip_prefix('/').and_then(of_windows);
            let folder = folder.ok_or_else(|| Problem::Parameter("path".into()))?;
            Ok(Asked::For(Link::Folder(folder)))
        }
        Ok(link) => Ok(Asked::For(link)),
        Err(Problem::Unknown) => own(text),
        Err(problem) => Err(problem),
    }
}

/// `text` is written as a link is, of a kind that the crate doesn't know.
fn own(text: &str) -> Result<Asked, Problem> {
    let rest = text.split_once("://").map_or("", |it| it.1);
    let (kind, more) = rest.split_at(rest.find(['/', '?']).unwrap_or(rest.len()));
    let asked = match &*kind.to_ascii_lowercase() {
        "new-task" => Asked::NewTask,
        "attention" => Asked::Attention,
        _ => return Err(Problem::Unknown),
    };
    // Neither takes anything.
    matches!(more, "" | "/").then_some(asked).ok_or(Problem::Malformed)
}

/// A folder as a link may name one, on this computer: for what one turned out to be.
pub fn folder(path: &str) -> Option<String> {
    let folder = match cfg!(windows) {
        true => of_windows(path),
        false => overterm_links::folder(path),
    };
    folder.filter(|it| is_showable(it))
}

/// A folder on a drive of this computer, plainly written. One that is a server's is none:
/// looking at it already says to that server who looks.
fn of_windows(path: &str) -> Option<String> {
    let is_end = |it: char| it == '/' || it == '\\';
    let (drive, rest) = path.split_at_checked(3)?;
    let bytes = drive.as_bytes();
    let is_drive = bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && drive.ends_with(is_end);
    let rest = rest.trim_end_matches(is_end);
    // Windows drops a dot and a blank at the end, and has streams behind a colon.
    let is_part = |it: &str| !it.is_empty() && !it.contains(':') && !it.ends_with(['.', ' ']);
    (is_drive && rest.split(is_end).all(is_part)).then(|| format!("{drive}{rest}"))
}

#[cfg(test)]
mod tests;
