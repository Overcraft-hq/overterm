//! opencode's conversations, which are in a database of its own and in no logs
//! (<https://github.com/anomalyco/opencode>, `packages/core/src/session/sql.ts`).
//!
//! Nothing here opens it: whoever has SQLite asks what is written here, reading only.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use jiff::Timestamp;

use crate::doing::shown;
use crate::place;

/// One that can be picked up again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kept {
    pub id: String,
    pub folder: String,
    pub title: Option<String>,
    /// What was asked last.
    pub request: Option<String>,
    pub updated: Timestamp,
}

/// Where the database is, whether it is there or not. The same on every system.
pub fn database(home: &Path, variable: impl Fn(&str) -> Option<OsString>) -> PathBuf {
    let named = |name| variable(name).map(PathBuf::from).filter(|path| path.is_absolute());
    let data = named("XDG_DATA_HOME").unwrap_or_else(|| home.join(".local/share"));
    let own = variable("OPENCODE_DB").filter(|name| !name.is_empty());
    // One that isn't whole is in that folder.
    data.join("opencode").join(own.unwrap_or_else(|| "opencode.db".into()))
}

/// A statement's rows, every value as text.
pub type Rows = Vec<Vec<Option<String>>>;

/// The `most` newest that were started in one of `folders` or below it, and whether
/// there may be older ones. `ask` runs a statement and gives up to so many of its
/// rows; `None` when it can't, and then the answer is none too: another version's
/// database, or one that is locked.
pub fn list(
    folders: &[String],
    most: usize,
    mut ask: impl FnMut(&str, usize) -> Option<Rows>,
) -> Option<(Vec<Kept>, bool)> {
    let folders: Vec<&String> = folders.iter().filter(|it| place::is_whole(it)).collect();
    if folders.is_empty() {
        return Some((Vec::new(), false));
    }
    let tables = ask("SELECT name FROM sqlite_master WHERE name = 'session_v2'", 1)?;
    let version = if tables.is_empty() { &FIRST } else { &SECOND };
    // Some have nothing to show and aren't listed.
    let limit = most.saturating_mul(4).max(1);
    let rows = ask(&statement(version, &folders, limit), limit)?;
    let may_have_more = rows.len() == limit;
    let mut kept: Vec<Kept> = rows
        .into_iter()
        .filter_map(kept)
        .filter(|it| folders.iter().any(|folder| place::is_in(&it.folder, folder)))
        .collect();
    let has_more = kept.len() > most || may_have_more;
    kept.truncate(most);
    Some((kept, has_more))
}

/// Where a version of it keeps them.
struct Version {
    sessions: &'static str,
    /// What was typed last in the session `s.id`: not what opencode adds to it, a
    /// file's text.
    request: &'static str,
}

const FIRST: Version = Version {
    sessions: "session",
    request: "SELECT json_extract(p.data, '$.text') FROM part p WHERE p.message_id = \
        (SELECT m.id FROM message m WHERE m.session_id = s.id \
        AND json_extract(m.data, '$.role') = 'user' ORDER BY m.time_created DESC LIMIT 1) \
        AND json_extract(p.data, '$.type') = 'text' \
        AND coalesce(json_extract(p.data, '$.synthetic'), 0) = 0 \
        ORDER BY p.time_created LIMIT 1",
};

/// It took the first one's sessions over, and leaves those as they were.
const SECOND: Version = Version {
    sessions: "session_v2",
    request: "SELECT json_extract(m.data, '$.text') FROM session_message m \
        WHERE m.session_id = s.id AND m.type = 'user' ORDER BY m.seq DESC LIMIT 1",
};

/// Not one of an agent that another started, and none that was put away. By the
/// folder's beginning and never with LIKE, for which `_` is any letter. It may find
/// too many: Windows' paths have no one way to be written.
fn statement(version: &Version, folders: &[&String], limit: usize) -> String {
    let Version { sessions, request } = version;
    let within: Vec<String> = folders
        .iter()
        .map(|folder| {
            let folder = folder.replace('\\', "/").replace('\'', "''");
            let folder = folder.trim_end_matches('/');
            format!("substr({DIRECTORY}, 1, length('{folder}/')) = lower('{folder}/')")
        })
        .collect();
    let within = within.join(" OR ");
    format!(
        "SELECT s.id, s.directory, s.title, s.time_updated, ({request}) FROM \
        (SELECT id, directory, title, time_updated FROM {sessions} \
        WHERE parent_id IS NULL AND time_archived IS NULL AND ({within}) \
        ORDER BY time_updated DESC, id DESC LIMIT {limit}) s \
        ORDER BY s.time_updated DESC, s.id DESC"
    )
}

/// It ends with one `/`, whichever way it is written.
const DIRECTORY: &str = r"lower(rtrim(replace(directory, '\', '/'), '/') || '/')";

/// `None` when nobody could say what it is: nothing was asked in it.
fn kept(row: Vec<Option<String>>) -> Option<Kept> {
    let [id, folder, title, updated, request] = <[_; 5]>::try_from(row).ok()?;
    let title = title.filter(|title| !title.starts_with(UNNAMED));
    let title = title.and_then(|title| shown(&title, 160));
    let request = request.and_then(|request| shown(&request, 400));
    if title.is_none() && request.is_none() {
        return None;
    }
    let updated = Timestamp::from_millisecond(updated?.parse().ok()?).ok()?;
    Some(Kept { id: id?, folder: folder?, title, request, updated })
}

/// What the first version called one that has no name yet, and the time behind it.
const UNNAMED: &str = "New session - ";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn where_its_database_is() {
        let home = if cfg!(windows) { r"C:\Users\ann" } else { "/home/ann" };
        let other = if cfg!(windows) { r"D:\data" } else { "/data" };
        let home = Path::new(home);
        let at = |name: &'static str, value: &str| {
            let value = OsString::from(value);
            database(home, move |it| (it == name).then(|| value.clone()))
        };
        let usual = home.join(".local/share/opencode/opencode.db");
        assert_eq!(at("", ""), usual);
        assert_eq!(at("XDG_DATA_HOME", ""), usual);
        assert_eq!(at("XDG_DATA_HOME", other), Path::new(other).join("opencode/opencode.db"));
        let file = Path::new(other).join("own.db");
        assert_eq!(at("OPENCODE_DB", file.to_str().unwrap()), file);
        assert_eq!(at("OPENCODE_DB", "own.db"), home.join(".local/share/opencode/own.db"));
        assert_eq!(at("OPENCODE_DB", ""), usual);
    }

    #[test]
    fn a_database_that_cannot_be_read_is_not_an_empty_one() {
        let folders = ["/src/shop".to_owned()];
        assert_eq!(list(&folders, 5, |_, _| None), None);
        assert_eq!(list(&folders, 5, |_, _| Some(Vec::new())), Some((Vec::new(), false)));
        // Nothing is asked for no folder.
        assert_eq!(list(&[], 5, |_, _| None), Some((Vec::new(), false)));
    }
}
