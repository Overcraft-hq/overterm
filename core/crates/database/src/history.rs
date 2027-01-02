//! What the consoles ran, and the queries kept by name: `history.json` and
//! `saved.json` beside `connections.json`, as Swift's `DatabaseModel` keeps
//! them (`HistoryItem`, `SavedQuery`, `DatabaseKeptFile`).
//!
//! - **A database secret is never in it**: every statement is masked
//!   (`monitoring::mask_secrets`) before it is kept, whoever ran it, and an
//!   older file's are masked again when it is read.
//! - **A file is read entry by entry**: one this version can't read hides no
//!   other and is written back as it was; a file that is no list is set
//!   aside; one that could neither be read nor moved is never written over.
//! - Each connection keeps its newest [`PER_CONNECTION`]: a busy one never
//!   pushes out another's.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::collation;
use crate::monitoring::mask_secrets;

/// Statements kept a connection.
pub const PER_CONNECTION: usize = 500;

/// Seconds from 1970 to 2001, where Swift's `Date` counts from.
const REFERENCE: f64 = 978_307_200.0;

/// Now, as Swift's `JSONEncoder` writes a `Date`: seconds since 2001.
pub fn now() -> f64 {
    jiff::Timestamp::now().as_millisecond() as f64 / 1000.0 - REFERENCE
}

/// One statement that ran, or an agent's that was refused.
#[derive(Clone, Debug, PartialEq)]
pub struct HistoryItem {
    pub id: String,
    pub connection: String,
    /// Masked.
    pub sql: String,
    /// Seconds since 2001.
    pub date: f64,
    pub rows: Option<i64>,
    pub error: Option<String>,
    /// Who ran it, when an agent did; `None`: the person.
    pub agent: Option<String>,
    /// An agent's statement refused or declined, never sent.
    pub refused: Option<bool>,
}

/// A query kept under a name, on its connection.
#[derive(Clone, Debug, PartialEq)]
pub struct SavedQuery {
    pub id: String,
    pub connection: String,
    pub name: String,
    pub text: String,
    pub date: f64,
}

/// Whose statements a connection's history shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Who {
    #[default]
    All,
    You,
    Agents,
}

impl Who {
    pub const ALL: [Who; 3] = [Who::All, Who::You, Who::Agents];

    pub fn title(self) -> &'static str {
        match self {
            Who::All => "All",
            Who::You => "You",
            Who::Agents => "Agents",
        }
    }

    pub fn includes(self, item: &HistoryItem) -> bool {
        match self {
            Who::All => true,
            Who::You => item.agent.is_none(),
            Who::Agents => item.agent.is_some(),
        }
    }
}

fn text(entry: &Map<String, Value>, key: &str) -> Option<String> {
    entry.get(key)?.as_str().map(str::to_owned)
}

/// An optional field: absent or null is `None`, a value of the wrong type
/// makes the entry unreadable, as Swift's decoder has it.
fn optional<T>(
    entry: &Map<String, Value>,
    key: &str,
    read: impl Fn(&Value) -> Option<T>,
) -> Result<Option<T>, ()> {
    match entry.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => read(value).map(Some).ok_or(()),
    }
}

fn uuid(entry: &Map<String, Value>, key: &str) -> Option<String> {
    let id = text(entry, key)?;
    is_uuid(&id).then(|| id.to_uppercase())
}

fn is_uuid(text: &str) -> bool {
    let parts: Vec<&str> = text.split('-').collect();
    parts.iter().map(|it| it.len()).eq([8, 4, 4, 4, 12])
        && parts.iter().all(|it| it.chars().all(|c| c.is_ascii_hexdigit()))
}

fn whole(value: &Value) -> Option<i64> {
    value.as_i64().or_else(|| value.as_f64().filter(|it| it.fract() == 0.0).map(|it| it as i64))
}

impl HistoryItem {
    /// One entry of the file; `None` where this version can't read it.
    pub fn read(entry: &Value) -> Option<HistoryItem> {
        let entry = entry.as_object()?;
        Some(HistoryItem {
            id: uuid(entry, "id")?,
            connection: uuid(entry, "connection")?,
            sql: text(entry, "sql")?,
            date: entry.get("date")?.as_f64()?,
            rows: optional(entry, "rows", whole).ok()?,
            error: optional(entry, "error", |it| it.as_str().map(str::to_owned)).ok()?,
            agent: optional(entry, "agent", |it| it.as_str().map(str::to_owned)).ok()?,
            refused: optional(entry, "refused", Value::as_bool).ok()?,
        })
    }

    /// As Swift's encoder writes it: absent optionals left out.
    pub fn written(&self) -> Value {
        let mut entry = Map::new();
        entry.insert("id".into(), self.id.clone().into());
        entry.insert("connection".into(), self.connection.clone().into());
        entry.insert("sql".into(), self.sql.clone().into());
        entry.insert("date".into(), self.date.into());
        if let Some(rows) = self.rows {
            entry.insert("rows".into(), rows.into());
        }
        if let Some(error) = &self.error {
            entry.insert("error".into(), error.clone().into());
        }
        if let Some(agent) = &self.agent {
            entry.insert("agent".into(), agent.clone().into());
        }
        if let Some(refused) = self.refused {
            entry.insert("refused".into(), refused.into());
        }
        Value::Object(entry)
    }
}

impl SavedQuery {
    pub fn read(entry: &Value) -> Option<SavedQuery> {
        let entry = entry.as_object()?;
        Some(SavedQuery {
            id: uuid(entry, "id")?,
            connection: uuid(entry, "connection")?,
            name: text(entry, "name")?,
            text: text(entry, "text")?,
            date: entry.get("date")?.as_f64()?,
        })
    }

    pub fn written(&self) -> Value {
        let mut entry = Map::new();
        entry.insert("id".into(), self.id.clone().into());
        entry.insert("connection".into(), self.connection.clone().into());
        entry.insert("name".into(), self.name.clone().into());
        entry.insert("text".into(), self.text.clone().into());
        entry.insert("date".into(), self.date.into());
        Value::Object(entry)
    }
}

/// The history with each connection's oldest past its cap gone, newest
/// first kept.
pub fn capped(items: Vec<HistoryItem>) -> Vec<HistoryItem> {
    let mut seen: HashMap<String, usize> = HashMap::new();
    items
        .into_iter()
        .filter(|item| {
            let count = seen.entry(item.connection.clone()).or_default();
            *count += 1;
            *count <= PER_CONNECTION
        })
        .collect()
}

/// Whether `text` holds `word`, case ignored.
fn holds(text: &str, word: &str) -> bool {
    text.to_lowercase().contains(&word.to_lowercase())
}

/// A connection's history, newest first, its statement, error or agent
/// matching every word of `search`, case ignored.
pub fn matching<'a>(
    items: &'a [HistoryItem],
    connection: &str,
    search: &str,
    who: Who,
) -> Vec<&'a HistoryItem> {
    let words: Vec<&str> = search.split_whitespace().collect();
    items
        .iter()
        .filter(|item| {
            item.connection == connection
                && who.includes(item)
                && words.iter().all(|word| {
                    holds(&item.sql, word)
                        || item.error.as_deref().is_some_and(|it| holds(it, word))
                        || item.agent.as_deref().is_some_and(|it| holds(it, word))
                })
        })
        .collect()
}

/// A connection's saved queries, by name as a person orders them.
pub fn saved_of<'a>(saved: &'a [SavedQuery], connection: &str) -> Vec<&'a SavedQuery> {
    let mut found: Vec<&SavedQuery> =
        saved.iter().filter(|it| it.connection == connection).collect();
    found.sort_by(|a, b| collation::standard_compare(&a.name, &b.name));
    found
}

/// Foundation's `whitespaces`: the spaces and the tab, not the line ends.
fn trim_spaces(text: &str) -> &str {
    text.trim_matches(|c: char| c == '\t' || (c.is_whitespace() && !is_line_end(c)))
}

fn is_line_end(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

/// A history's words (Swift's `DatabaseHistoryText`).
pub mod words {
    use super::HistoryItem;

    pub fn count(count: usize) -> String {
        if count == 1 { "1 statement".into() } else { format!("{count} statements") }
    }

    /// When it ran: "just now", "5 min ago", "3 h ago", else the day and
    /// time where the person is. Dates in seconds since 2001.
    pub fn when(date: f64, now: f64) -> String {
        let seconds = now - date;
        if seconds < 60.0 {
            return "just now".into();
        }
        if seconds < 3600.0 {
            return format!("{} min ago", (seconds / 60.0) as i64);
        }
        if seconds < 86_400.0 {
            return format!("{} h ago", (seconds / 3600.0) as i64);
        }
        let millis = ((date + super::REFERENCE) * 1000.0) as i64;
        jiff::Timestamp::from_millisecond(millis)
            .map(|it| {
                it.to_zoned_datetime(jiff::tz::TimeZone::system())
                    .strftime("%Y-%m-%d %H:%M")
                    .to_string()
            })
            .unwrap_or_default()
    }

    /// Its rows, or its error.
    pub fn outcome(item: &HistoryItem) -> String {
        let flat = |text: &str| text.replace('\n', " ");
        if item.refused == Some(true) {
            return format!("Not run: {}", flat(item.error.as_deref().unwrap_or("refused")));
        }
        if let Some(error) = &item.error {
            return format!("Failed: {}", flat(error));
        }
        match item.rows {
            None => "Done".into(),
            Some(1) => "1 row".into(),
            Some(rows) => format!("{rows} rows"),
        }
    }

    /// Who ran it: you, or the agent's call.
    pub fn who(item: &HistoryItem) -> &str {
        item.agent.as_deref().unwrap_or("You")
    }

    /// What agents did on the connection; `None` when none asked here.
    pub fn agent_summary<'a>(agents: impl IntoIterator<Item = &'a HistoryItem>) -> Option<String> {
        let (mut ran, mut refused) = (0, 0);
        for item in agents {
            if item.refused == Some(true) { refused += 1 } else { ran += 1 }
        }
        if ran + refused == 0 {
            return None;
        }
        let refused =
            if refused > 0 { format!(", {refused} refused or declined") } else { String::new() };
        Some(format!("Agents: {ran} run{refused}"))
    }
}

/// One of the client's own JSON lists, read entry by entry.
#[derive(Debug)]
pub struct KeptFile {
    path: PathBuf,
    /// What its entries are, for the panel's words.
    one: &'static str,
    many: &'static str,
    unread: Vec<Value>,
    aside: Option<PathBuf>,
    locked: Option<String>,
    failure: Option<String>,
}

impl KeptFile {
    pub fn new(path: impl Into<PathBuf>, one: &'static str, many: &'static str) -> KeptFile {
        KeptFile {
            path: path.into(),
            one,
            many,
            unread: Vec::new(),
            aside: None,
            locked: None,
            failure: None,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Its entries this version reads; the others kept to be written back.
    pub fn list<T>(&mut self, read: impl Fn(&Value) -> Option<T>) -> Vec<T> {
        self.unread.clear();
        self.aside = None;
        self.locked = None;
        let bytes = match overterm_platform::kept::read(&self.path, 256 << 20) {
            Ok(Some(bytes)) => bytes,
            Ok(None) => return Vec::new(),
            Err(error) => {
                self.locked = Some(error.to_string());
                return Vec::new();
            }
        };
        let Some(entries) = serde_json::from_slice::<Value>(&bytes)
            .ok()
            .and_then(|it| if let Value::Array(it) = it { Some(it) } else { None })
        else {
            let stamp = jiff::Timestamp::now()
                .to_zoned_datetime(jiff::tz::TimeZone::system())
                .strftime("%Y-%m-%d-%H%M%S")
                .to_string();
            match overterm_platform::kept::set_aside(&self.path, stamp) {
                Ok(aside) => self.aside = Some(aside),
                Err(_) => {
                    self.locked =
                        Some("It isn't the JSON it should be, and couldn't be moved aside.".into())
                }
            }
            return Vec::new();
        };
        let mut found = Vec::new();
        for entry in entries {
            match read(&entry) {
                Some(it) => found.push(it),
                None => self.unread.push(entry),
            }
        }
        found
    }

    /// Written whole, the user's alone, what wasn't read after what was —
    /// never over a file that was not read.
    pub fn write(&mut self, entries: Vec<Value>) {
        if self.locked.is_some() {
            return;
        }
        let all: Vec<Value> = entries.into_iter().chain(self.unread.iter().cloned()).collect();
        let text = crate::json::serialization_compact(&Value::Array(all));
        match overterm_platform::kept::write(&self.path, text.as_bytes()) {
            Ok(()) => self.failure = None,
            Err(error) => self.failure = Some(error.to_string()),
        }
    }

    /// What the panel says about the file; `None` when all of it was read
    /// and what changed was written.
    pub fn note(&self) -> Option<String> {
        let name = self.path.file_name().map(|it| it.to_string_lossy()).unwrap_or_default();
        if let Some(locked) = &self.locked {
            return Some(format!(
                "The {} weren't read, and changes to them aren't saved: {name} is left as it is. {locked}",
                self.many
            ));
        }
        if let Some(failure) = &self.failure {
            return Some(format!("The {} couldn't be saved: {failure}", self.many));
        }
        if let Some(aside) = &self.aside {
            let aside = aside.file_name().map(|it| it.to_string_lossy()).unwrap_or_default();
            return Some(format!(
                "The {} couldn't be read: {name} is kept as {aside}, and a new one is begun.",
                self.many
            ));
        }
        match self.unread.len() {
            0 => None,
            1 => Some(format!(
                "1 {} isn't shown: this version of Overterm can't read it. Kept in the file as it is.",
                self.one
            )),
            count => Some(format!(
                "{count} {} aren't shown: this version of Overterm can't read them. Kept in the file as they are.",
                self.many
            )),
        }
    }
}

/// The history and the saved queries, as the app keeps them. Connections
/// of this run only (found, not saved) are kept in memory alone.
#[derive(Debug)]
pub struct Kept {
    pub history: Vec<HistoryItem>,
    pub saved: Vec<SavedQuery>,
    history_file: Option<KeptFile>,
    saved_file: Option<KeptFile>,
    /// Connections whose statements and queries are never written.
    pub run_only: Vec<String>,
}

impl Kept {
    /// Over the two files in `folder`, read now; an older file's statements
    /// masked and written again.
    pub fn open(folder: &Path) -> Kept {
        let mut history_file = KeptFile::new(
            folder.join("history.json"),
            "query of the history",
            "queries of the history",
        );
        let mut saved_file =
            KeptFile::new(folder.join("saved.json"), "saved query", "saved queries");
        let read = history_file.list(HistoryItem::read);
        let masked: Vec<HistoryItem> = read
            .iter()
            .cloned()
            .map(|mut it| {
                it.sql = mask_secrets(&it.sql);
                it
            })
            .collect();
        if masked.iter().map(|it| &it.sql).ne(read.iter().map(|it| &it.sql)) {
            history_file.write(masked.iter().map(HistoryItem::written).collect());
        }
        let saved = saved_file.list(SavedQuery::read);
        Kept {
            history: masked,
            saved,
            history_file: Some(history_file),
            saved_file: Some(saved_file),
            run_only: Vec::new(),
        }
    }

    /// Kept in memory only: a test's, an isolated run's without a folder.
    pub fn in_memory() -> Kept {
        Kept {
            history: Vec::new(),
            saved: Vec::new(),
            history_file: None,
            saved_file: None,
            run_only: Vec::new(),
        }
    }

    /// What the panel says about the two files.
    pub fn notes(&self) -> Vec<String> {
        [&self.saved_file, &self.history_file]
            .into_iter()
            .filter_map(|it| it.as_ref().and_then(KeptFile::note))
            .collect()
    }

    /// What ran, kept — masked first, whoever ran it.
    pub fn record(&mut self, id: String, item: Recorded<'_>) {
        let Recorded { sql, connection, rows, error, agent, refused } = item;
        self.history.insert(
            0,
            HistoryItem {
                id,
                connection: connection.to_owned(),
                sql: mask_secrets(sql),
                date: now(),
                rows,
                error,
                agent,
                refused: refused.then_some(true),
            },
        );
        self.history = capped(std::mem::take(&mut self.history));
        if !self.run_only.iter().any(|it| it == connection) {
            self.write_history();
        }
    }

    fn write_history(&mut self) {
        let Some(file) = &mut self.history_file else { return };
        let entries = self
            .history
            .iter()
            .filter(|it| !self.run_only.contains(&it.connection))
            .map(HistoryItem::written)
            .collect();
        file.write(entries);
    }

    fn write_saved(&mut self) {
        let Some(file) = &mut self.saved_file else { return };
        let entries = self
            .saved
            .iter()
            .filter(|it| !self.run_only.contains(&it.connection))
            .map(SavedQuery::written)
            .collect();
        file.write(entries);
    }

    /// Kept under the name; one of the same name on the connection is
    /// replaced. `id` is the new one's, where none is replaced.
    pub fn save(&mut self, id: String, name: &str, text: &str, connection: &str) -> SavedQuery {
        let name = trim_spaces(name).to_owned();
        let at = self.saved.iter().position(|it| it.connection == connection && it.name == name);
        let query = match at {
            Some(at) => {
                self.saved[at].text = text.to_owned();
                self.saved[at].date = now();
                self.saved[at].clone()
            }
            None => {
                let query = SavedQuery {
                    id,
                    connection: connection.to_owned(),
                    name,
                    text: text.to_owned(),
                    date: now(),
                };
                self.saved.push(query.clone());
                query
            }
        };
        self.write_saved();
        query
    }

    pub fn rename(&mut self, id: &str, name: &str) {
        let Some(query) = self.saved.iter_mut().find(|it| it.id == id) else { return };
        query.name = trim_spaces(name).to_owned();
        self.write_saved();
    }

    pub fn remove(&mut self, id: &str) {
        self.saved.retain(|it| it.id != id);
        self.write_saved();
    }

    /// A connection deleted: its saved queries go with it — nothing else
    /// can run them. Its history stays, as Swift's does.
    pub fn forget(&mut self, connection: &str) {
        if self.saved.iter().any(|it| it.connection == connection) {
            self.saved.retain(|it| it.connection != connection);
            self.write_saved();
        }
    }
}

/// What [`Kept::record`] keeps.
#[derive(Clone, Debug, Default)]
pub struct Recorded<'a> {
    pub sql: &'a str,
    pub connection: &'a str,
    pub rows: Option<i64>,
    pub error: Option<String>,
    pub agent: Option<String>,
    pub refused: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHOP: &str = "6E1C2D0A-0000-4000-8000-000000000001";
    const CACHE: &str = "6E1C2D0A-0000-4000-8000-000000000002";

    fn item(connection: &str, sql: &str) -> HistoryItem {
        HistoryItem {
            id: "6E1C2D0A-0000-4000-8000-0000000000AA".into(),
            connection: connection.into(),
            sql: sql.into(),
            date: 1.0,
            rows: None,
            error: None,
            agent: None,
            refused: None,
        }
    }

    #[test]
    fn each_connection_keeps_its_newest_five_hundred() {
        let mut items: Vec<HistoryItem> =
            (0..PER_CONNECTION + 3).map(|_| item(SHOP, "a")).collect();
        items.insert(PER_CONNECTION + 1, item(CACHE, "b"));
        let capped = capped(items);
        assert_eq!(capped.len(), PER_CONNECTION + 1);
        assert_eq!(capped.iter().filter(|it| it.connection == CACHE).count(), 1);
    }

    #[test]
    fn a_secret_is_never_written_and_unread_entries_are_kept() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("history.json");
        let old = r#"[{"id":"6E1C2D0A-0000-4000-8000-0000000000AA","connection":"6E1C2D0A-0000-4000-8000-000000000001","sql":"ALTER USER bob PASSWORD 'hunter2'","date":10},{"what":"later"}]"#;
        std::fs::write(&file, old).unwrap();
        let mut kept = Kept::open(folder.path());
        assert_eq!(kept.history.len(), 1);
        let written = std::fs::read_to_string(&file).unwrap();
        assert!(!written.contains("hunter2"), "masked when read: {written}");
        assert!(written.contains("later"), "kept as it was");
        assert_eq!(
            kept.notes(),
            [
                "1 query of the history isn't shown: this version of Overterm can't read it. Kept in the file as it is."
            ]
        );
        let recorded = Recorded {
            sql: "CREATE USER x IDENTIFIED BY 'sesame'",
            connection: SHOP,
            rows: Some(0),
            ..Recorded::default()
        };
        kept.record("6E1C2D0A-0000-4000-8000-0000000000AB".into(), recorded);
        let written = std::fs::read_to_string(&file).unwrap();
        assert!(!written.contains("sesame"), "{written}");
        let again = Kept::open(folder.path());
        assert_eq!(again.history.len(), 2);
        assert_eq!(again.history[0].rows, Some(0));
    }

    #[test]
    fn a_file_that_is_no_list_is_set_aside() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join("saved.json"), "{ not json").unwrap();
        let kept = Kept::open(folder.path());
        let notes = kept.notes();
        assert!(
            notes[0].starts_with(
                "The saved queries couldn't be read: saved.json is kept as saved.unreadable-"
            ),
            "{notes:?}"
        );
    }

    #[test]
    fn a_saved_query_of_the_same_name_is_replaced_and_listed_by_name() {
        let folder = tempfile::tempdir().unwrap();
        let mut kept = Kept::open(folder.path());
        kept.save("6E1C2D0A-0000-4000-8000-0000000000B1".into(), " Orders 10 ", "SELECT 1", SHOP);
        kept.save("6E1C2D0A-0000-4000-8000-0000000000B2".into(), "Orders 9", "SELECT 2", SHOP);
        kept.save("6E1C2D0A-0000-4000-8000-0000000000B3".into(), "Orders 10", "SELECT 3", SHOP);
        let names: Vec<&str> =
            saved_of(&kept.saved, SHOP).iter().map(|it| it.name.as_str()).collect();
        assert_eq!(names, ["Orders 9", "Orders 10"]);
        assert_eq!(kept.saved.iter().find(|it| it.name == "Orders 10").unwrap().text, "SELECT 3");
        let again = Kept::open(folder.path());
        assert_eq!(again.saved.len(), 2);
        kept.forget(SHOP);
        assert!(Kept::open(folder.path()).saved.is_empty());
    }

    #[test]
    fn a_connection_of_this_run_only_is_never_written() {
        let folder = tempfile::tempdir().unwrap();
        let mut kept = Kept::open(folder.path());
        kept.run_only.push(CACHE.into());
        let recorded = Recorded { sql: "SELECT 1", connection: CACHE, ..Recorded::default() };
        kept.record("6E1C2D0A-0000-4000-8000-0000000000AB".into(), recorded);
        assert_eq!(kept.history.len(), 1);
        assert!(!folder.path().join("history.json").exists());
    }
}
