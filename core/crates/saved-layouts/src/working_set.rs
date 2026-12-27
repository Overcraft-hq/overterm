//! What a checkout is worked with (Swift's `WorkingSet`, `WorkingSetStore`):
//! its browser pages, its API collection's environment, a database
//! connection, its compose project — remembered on a press, put back by one
//! palette action. Kept in the app's support folder, `working-sets.json`, by
//! the checkout's real path, readable by its owner alone; never in the
//! checkout. A page's address is kept only to its first path segment: a
//! token further down is never written to disk.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::hash::{BuildHasher, Hasher};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use overterm_browser::url::Url;
use overterm_platform::{Folder, Folders};
use serde_json::{Map, Value, json};

/// At most this many pages are kept.
pub const MAX_PAGES: usize = 8;

/// One checkout's working set.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkingSet {
    pub checkout: String,
    /// The pages' addresses cut to their scheme, host, port and first path
    /// segment ([`kept`]).
    pub pages: Vec<String>,
    pub api_environment: Option<String>,
    /// The connection's id, a UUID as Foundation writes one: upper case.
    pub database: Option<String>,
    pub database_name: Option<String>,
    pub compose_project: Option<String>,
    /// When it was remembered, in whole seconds since 1970.
    pub saved: i64,
}

impl WorkingSet {
    /// A set with `pages` kept as [`kept`] cuts them, each once, at most
    /// [`MAX_PAGES`].
    pub fn new(checkout: impl Into<String>, pages: &[Url], saved: i64) -> WorkingSet {
        let mut kept_pages: Vec<String> = Vec::new();
        for page in pages.iter().filter_map(kept) {
            if !kept_pages.contains(&page) {
                kept_pages.push(page);
            }
        }
        kept_pages.truncate(MAX_PAGES);
        WorkingSet {
            checkout: checkout.into(),
            pages: kept_pages,
            api_environment: None,
            database: None,
            database_name: None,
            compose_project: None,
            saved,
        }
    }

    /// The connection to show among `connections` (id, name): the one kept by
    /// its id; by name only for a set kept without one — another connection
    /// that took the name of a removed one is never shown in its place.
    pub fn database_connection(&self, connections: &[(String, String)]) -> Option<String> {
        if let Some(database) = &self.database {
            return connections
                .iter()
                .find(|(id, _)| id.eq_ignore_ascii_case(database))
                .map(|(id, _)| id.clone());
        }
        let name = self.database_name.as_ref()?;
        connections.iter().find(|(_, it)| it == name).map(|(id, _)| id.clone())
    }

    /// Nothing to put back. A database known only by its name doesn't count.
    pub fn is_empty(&self) -> bool {
        self.pages.is_empty()
            && self.api_environment.is_none()
            && self.database.is_none()
            && self.compose_project.is_none()
    }

    /// What it puts back, a line each — the sheet's words.
    pub fn lines(&self) -> Vec<String> {
        let mut out = Vec::new();
        if !self.pages.is_empty() {
            out.push(format!("Browser: {}", self.pages.join(", ")));
        }
        if let Some(api) = &self.api_environment {
            out.push(format!("API environment: {api}"));
        }
        if let Some(name) = &self.database_name {
            out.push(format!("Database: {name}"));
        }
        if let Some(project) = &self.compose_project {
            out.push(format!("Compose project: {project}, shown on the Docker page"));
        }
        out
    }
}

/// An address as it is kept: http(s) only, its scheme, host, port and first
/// path segment — `http://localhost:3000/orders/42?token=…` is kept as
/// `http://localhost:3000/orders`: an id, a token or a name further down the
/// path is never written to disk.
pub fn kept(url: &Url) -> Option<String> {
    let scheme = url.scheme_lowercased().filter(|it| it == "http" || it == "https")?;
    let host = url.encoded_host().filter(|it| !it.is_empty())?;
    let mut out = format!("{scheme}://{host}");
    if let Some(port) = url.port() {
        out.push_str(&format!(":{port}"));
    }
    if let Some(first) = url.encoded_path().split('/').find(|it| !it.is_empty()) {
        out.push('/');
        out.push_str(first);
    }
    Some(out)
}

/// A local address's port moved where the checkout's stack runs on ports of
/// its own (`from` → `to`): `http://localhost:8080/v1` →
/// `http://localhost:18080/v1`. None when it isn't local or its port didn't
/// move.
pub fn followed(value: &str, moves: &BTreeMap<i64, i64>) -> Option<String> {
    let url = Url::parse(value.trim_matches([' ', '\t']))?;
    let host = url.host()?.to_lowercase();
    if !["localhost", "127.0.0.1", "0.0.0.0", "::1"].contains(&host.as_str()) {
        return None;
    }
    let port = url.port()?;
    let to = *moves.get(&port).filter(|to| **to != port)?;
    Some(url.with_port(to).as_str().to_string())
}

// The file.

/// Where they are kept: `working-sets.json` in the support folder.
pub fn file(folders: &Folders) -> PathBuf {
    folders.path(Folder::Support).join("working-sets.json")
}

/// The key a checkout is kept by: its real path, or its path as written
/// where it isn't there. Spelled alike on every system — `/` between the
/// parts, and on Windows without the `\\?\` its real path is given with
/// (`C:/work/shop`) — so the file reads the same wherever it is.
pub fn key(checkout: &Path) -> String {
    let path = fs::canonicalize(checkout).unwrap_or_else(|_| standardized(checkout));
    let text = path.to_string_lossy();
    if cfg!(windows) { windows_key(&text) } else { text.into_owned() }
}

/// A Windows path as a key: `/` between the parts, a verbatim path's
/// `\\?\` left out (`\\?\UNC\server\share` as `//server/share`).
fn windows_key(text: &str) -> String {
    let slashed = text.replace('\\', "/");
    match slashed.strip_prefix("//?/") {
        Some(rest) => {
            rest.strip_prefix("UNC/").map_or_else(|| rest.to_owned(), |it| format!("//{it}"))
        }
        None => slashed,
    }
}

fn standardized(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

/// A UUID as Foundation reads one (any case), as it writes one (upper case).
fn uuid(text: &str) -> Option<String> {
    let groups: Vec<&str> = text.split('-').collect();
    let well_formed = groups.len() == 5
        && groups.iter().zip([8, 4, 4, 4, 12]).all(|(group, length)| {
            group.len() == length && group.bytes().all(|it| it.is_ascii_hexdigit())
        });
    well_formed.then(|| text.to_ascii_uppercase())
}

/// `.iso8601`'s dates: `2027-01-15T08:00:00Z`, or with `+03:00` or `+0300`
/// — no fractions, upper-case `T` and `Z`. In seconds since 1970.
fn date(text: &str) -> Option<i64> {
    let bytes = text.as_bytes();
    if bytes.len() < 20 || bytes[10] != b'T' {
        return None;
    }
    let digits = |from: usize, to: usize| -> Option<i64> {
        let part = text.get(from..to)?;
        part.bytes().all(|it| it.is_ascii_digit()).then(|| part.parse().ok())?
    };
    let separators = [(4, b'-'), (7, b'-'), (13, b':'), (16, b':')];
    if separators.iter().any(|(at, c)| bytes[*at] != *c) {
        return None;
    }
    let (year, month, day) = (digits(0, 4)?, digits(5, 7)?, digits(8, 10)?);
    let (hour, minute, second) = (digits(11, 13)?, digits(14, 16)?, digits(17, 19)?);
    let zone = &text[19..];
    let offset = match zone {
        "Z" => 0,
        _ => {
            let sign = match zone.as_bytes().first() {
                Some(b'+') => 1,
                Some(b'-') => -1,
                _ => return None,
            };
            let rest = &zone[1..];
            let (hours, minutes) = match rest.len() {
                5 if rest.as_bytes()[2] == b':' => (rest.get(..2)?, rest.get(3..)?),
                4 => (rest.get(..2)?, rest.get(2..)?),
                _ => return None,
            };
            let number = |it: &str| {
                it.bytes().all(|b| b.is_ascii_digit()).then(|| it.parse::<i64>().ok())?
            };
            sign * (number(hours)? * 3600 + number(minutes)? * 60)
        }
    };
    let civil = jiff::civil::DateTime::new(
        i16::try_from(year).ok()?,
        i8::try_from(month).ok()?,
        i8::try_from(day).ok()?,
        i8::try_from(hour).ok()?,
        i8::try_from(minute).ok()?,
        i8::try_from(second).ok()?,
        0,
    )
    .ok()?;
    let utc = jiff::tz::TimeZone::UTC.to_timestamp(civil).ok()?.as_second();
    Some(utc - offset)
}

/// A date as `.iso8601` writes one: in UTC, `Z`.
fn date_text(seconds: i64) -> String {
    jiff::Timestamp::from_second(seconds)
        .map(|it| it.strftime("%Y-%m-%dT%H:%M:%SZ").to_string())
        .unwrap_or_default()
}

fn optional_text(object: &Map<String, Value>, key: &str) -> Result<Option<String>, ()> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(()),
    }
}

fn set_from(value: &Value) -> Result<WorkingSet, ()> {
    let object = value.as_object().ok_or(())?;
    let checkout = object.get("checkout").and_then(Value::as_str).ok_or(())?;
    // A synthesized decoder asks for every field that isn't optional.
    let pages = object.get("pages").and_then(Value::as_array).ok_or(())?;
    let pages = pages
        .iter()
        .map(|it| it.as_str().map(str::to_string).ok_or(()))
        .collect::<Result<Vec<_>, ()>>()?;
    let database = match optional_text(object, "database")? {
        Some(text) => Some(uuid(&text).ok_or(())?),
        None => None,
    };
    let saved = object.get("saved").and_then(Value::as_str).and_then(date).ok_or(())?;
    Ok(WorkingSet {
        checkout: checkout.to_string(),
        pages,
        api_environment: optional_text(object, "apiEnvironment")?,
        database,
        database_name: optional_text(object, "databaseName")?,
        compose_project: optional_text(object, "composeProject")?,
        saved,
    })
}

/// The sets in `bytes`, by key, as Swift's `JSONDecoder` reads them: one
/// that doesn't read makes the whole file unreadable.
pub fn decode(bytes: &[u8]) -> Option<BTreeMap<String, WorkingSet>> {
    let value: Value = serde_json::from_slice(bytes).ok()?;
    let object = value.as_object()?;
    object.iter().map(|(key, it)| Some((key.clone(), set_from(it).ok()?))).collect()
}

fn set_json(set: &WorkingSet) -> Value {
    let mut object = Map::new();
    object.insert("checkout".into(), json!(set.checkout));
    object.insert("pages".into(), json!(set.pages));
    for (key, value) in [
        ("apiEnvironment", &set.api_environment),
        ("database", &set.database),
        ("databaseName", &set.database_name),
        ("composeProject", &set.compose_project),
    ] {
        if let Some(value) = value {
            object.insert(key.into(), json!(value));
        }
    }
    object.insert("saved".into(), json!(date_text(set.saved)));
    Value::Object(object)
}

/// The file's text, as `JSONEncoder` writes it: pretty, keys sorted.
pub fn encode(table: &BTreeMap<String, WorkingSet>) -> String {
    let object: Map<String, Value> =
        table.iter().map(|(key, set)| (key.clone(), set_json(set))).collect();
    overterm_foundation::encoder_pretty(&Value::Object(object))
}

/// The working sets, one a checkout, read from their file once.
pub struct Store {
    file: PathBuf,
    table: Option<BTreeMap<String, WorkingSet>>,
}

impl Store {
    pub fn new(file: impl Into<PathBuf>) -> Store {
        Store { file: file.into(), table: None }
    }

    /// The table: none when there is no file, and none when it can't be
    /// read — that one is set aside, never written over.
    fn load(&mut self) -> &mut BTreeMap<String, WorkingSet> {
        let file = &self.file;
        self.table.get_or_insert_with(|| {
            let Ok(bytes) = fs::read(file) else { return BTreeMap::new() };
            decode(&bytes).unwrap_or_else(|| {
                overterm_foundation::set_aside(file);
                BTreeMap::new()
            })
        })
    }

    pub fn working_set(&mut self, checkout: &Path) -> Option<WorkingSet> {
        self.load().get(&key(checkout)).cloned()
    }

    /// Kept, over the one before; written at once, readable by its owner
    /// alone from its first byte.
    pub fn remember(&mut self, set: WorkingSet, checkout: &Path) -> io::Result<()> {
        let table = self.load();
        table.insert(key(checkout), set);
        let text = encode(table);
        if let Some(folder) = self.file.parent() {
            fs::create_dir_all(folder)?;
        }
        write_privately(text.as_bytes(), &self.file)
    }
}

/// `bytes` in `file`, never readable by others, not even for a moment, and
/// never half written: a new file beside it made 0600, written, synced, then
/// renamed over it.
pub fn write_privately(bytes: &[u8], file: &Path) -> io::Result<()> {
    let folder = file.parent().ok_or_else(|| io::Error::other("no folder"))?;
    let name = file.file_name().ok_or_else(|| io::Error::other("no name"))?;
    let random = std::collections::hash_map::RandomState::new().build_hasher().finish();
    let temporary = folder.join(format!(".{}.{random:016x}", name.to_string_lossy()));
    let written = (|| {
        let mut new = private_new(&temporary)?;
        new.write_all(bytes)?;
        new.sync_all()?;
        drop(new);
        fs::rename(&temporary, file)
    })();
    if written.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    written
}

/// A new file — never one that is there, never through a link — made 0600.
fn private_new(path: &Path) -> io::Result<File> {
    let mut options = File::options();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        options.mode(0o600).custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32);
        let file = options.open(path)?;
        // The umask may only take bits away; this says them all.
        file.set_permissions(fs::Permissions::from_mode(0o600))?;
        Ok(file)
    }
    #[cfg(not(unix))]
    options.open(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_windows_checkout_is_kept_by_its_path_with_slashes() {
        assert_eq!(windows_key(r"\\?\C:\work\shop"), "C:/work/shop");
        assert_eq!(windows_key(r"\\?\UNC\server\share\shop"), "//server/share/shop");
        assert_eq!(windows_key(r"D:\x"), "D:/x");
        assert_eq!(windows_key(r"\repo\shop"), "/repo/shop");
    }

    #[cfg(windows)]
    #[test]
    fn a_real_checkout_on_windows_is_kept_with_its_drive() {
        let folder = std::env::temp_dir();
        let key = key(&folder);
        assert!(!key.contains('\\') && !key.starts_with("//?/"), "{key}");
        assert_eq!(key.as_bytes().get(1), Some(&b':'), "{key}");
    }

    /// As `JSONDecoder`'s `.iso8601` took them on macOS 27.
    #[test]
    fn dates_as_foundation_reads_them() {
        assert_eq!(date("2027-01-15T08:00:00Z"), Some(1_800_000_000));
        assert_eq!(date("2027-01-15T08:00:00+03:00"), Some(1_799_989_200));
        assert_eq!(date("2027-01-15T08:00:00+0300"), Some(1_799_989_200));
        for refused in [
            "2027-01-15t08:00:00z",
            "2027-01-15 08:00:00Z",
            "2027-01-15T08:00Z",
            "2027-01-15T08:00:00.5Z",
            "2027-02-30T08:00:00Z",
            "2027-01-15T08:00:00",
        ] {
            assert_eq!(date(refused), None, "{refused}");
        }
        assert_eq!(date_text(1_799_989_200), "2027-01-15T05:00:00Z");
    }
}
