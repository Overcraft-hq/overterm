//! History on disk (Swift's `BrowserHistoryStore`): one SQLite file in the
//! support folder, 0600 from its first byte in a 0700 folder, never through
//! a link, deleted rows zeroed. A page a row per profile, its visits beside
//! it (for frecency and Clear History's ranges), an FTS5 index over titles
//! and addresses for the address field's words, and the bare address indexed
//! for its inline completion — the same tables as Swift's, so either reads
//! the other's file.
//!
//! Every call is made by one owner at a time (the history's own thread).

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use overterm_database_sqlite::file::{Bound, Cell, Connection};

use crate::history::{self, Entry};
use crate::url::Url;

/// Its name in the app's own folder, and in Swift's.
pub const FILE: &str = "BrowserHistory.sqlite";

const TABLES: &str = "
CREATE TABLE IF NOT EXISTS pages(
    id INTEGER PRIMARY KEY,
    profile TEXT NOT NULL,
    url TEXT NOT NULL,
    bare TEXT NOT NULL,
    host TEXT NOT NULL,
    title TEXT NOT NULL DEFAULT '',
    visit_count INTEGER NOT NULL DEFAULT 0,
    typed_count INTEGER NOT NULL DEFAULT 0,
    last_visit REAL NOT NULL,
    frecency REAL NOT NULL DEFAULT 0,
    UNIQUE(profile, url)
);
CREATE INDEX IF NOT EXISTS pages_bare ON pages(profile, bare);
CREATE INDEX IF NOT EXISTS pages_frecency ON pages(profile, frecency DESC);
CREATE INDEX IF NOT EXISTS pages_last ON pages(last_visit);
CREATE INDEX IF NOT EXISTS pages_host ON pages(profile, host);
CREATE TABLE IF NOT EXISTS visits(
    id INTEGER PRIMARY KEY,
    page INTEGER NOT NULL REFERENCES pages(id) ON DELETE CASCADE,
    time REAL NOT NULL,
    typed INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS visits_page ON visits(page, time DESC);
CREATE INDEX IF NOT EXISTS visits_time ON visits(time);
CREATE VIRTUAL TABLE IF NOT EXISTS pages_fts USING fts5(title, url, content='pages', content_rowid='id', prefix='2 3');
CREATE TRIGGER IF NOT EXISTS pages_ai AFTER INSERT ON pages BEGIN
    INSERT INTO pages_fts(rowid, title, url) VALUES (new.id, new.title, new.bare);
END;
CREATE TRIGGER IF NOT EXISTS pages_ad AFTER DELETE ON pages BEGIN
    INSERT INTO pages_fts(pages_fts, rowid, title, url) VALUES ('delete', old.id, old.title, old.bare);
END;
CREATE TRIGGER IF NOT EXISTS pages_au AFTER UPDATE OF title, bare ON pages BEGIN
    INSERT INTO pages_fts(pages_fts, rowid, title, url) VALUES ('delete', old.id, old.title, old.bare);
    INSERT INTO pages_fts(rowid, title, url) VALUES (new.id, new.title, new.bare);
END;
CREATE TABLE IF NOT EXISTS icons(host TEXT PRIMARY KEY, data BLOB NOT NULL, fetched REAL NOT NULL);
";

const COLUMNS: &str =
    "p.id, p.profile, p.url, p.title, p.visit_count, p.typed_count, p.last_visit, p.frecency";

/// The history's file, open or not.
pub struct HistoryStore {
    file: PathBuf,
    db: Option<Connection>,
}

impl HistoryStore {
    /// The file at `file`, made when it isn't there. One that can't be made
    /// or opened leaves the store closed: every call then does nothing.
    pub fn open(file: impl Into<PathBuf>) -> HistoryStore {
        let file = file.into();
        let db = open(&file).ok();
        if let Some(db) = &db {
            let _ = db.exec(
                "PRAGMA journal_mode = WAL; PRAGMA secure_delete = ON; PRAGMA foreign_keys = ON;",
            );
            let _ = db.exec(TABLES);
        }
        HistoryStore { file, db }
    }

    pub fn file(&self) -> &Path {
        &self.file
    }

    pub fn is_open(&self) -> bool {
        self.db.is_some()
    }

    fn rows(&self, sql: &str, values: &[Bound<'_>]) -> Vec<Vec<Cell>> {
        self.db.as_ref().and_then(|db| db.query(sql, values).ok()).unwrap_or_default()
    }

    fn run(&self, sql: &str, values: &[Bound<'_>]) {
        if let Some(db) = &self.db {
            let _ = db.query(sql, values);
        }
    }

    fn exec(&self, sql: &str) {
        if let Some(db) = &self.db {
            let _ = db.exec(sql);
        }
    }

    fn last_id(&self) -> i64 {
        self.rows("SELECT last_insert_rowid();", &[]).first().map_or(0, |row| row[0].int())
    }

    /// A visit: the page's row made or brought up to date, a visit added —
    /// unless the same page was visited within [`history::REVISIT_WINDOW`],
    /// which only updates its title — and its frecency computed again.
    pub fn record(&self, url: &str, title: &str, profile: &str, typed: bool, at: f64) {
        let Some(page) = Url::parse(url) else { return };
        let bare = history::bare(url);
        let host = page.host().map(|it| it.to_lowercase()).unwrap_or_default();
        self.exec("BEGIN IMMEDIATE;");
        let existing = self
            .rows(
                "SELECT id, last_visit FROM pages WHERE profile=? AND url=?;",
                &[Bound::Text(profile), Bound::Text(url)],
            )
            .first()
            .map(|row| (row[0].int(), row[1].real()));
        let typed_one = i64::from(typed);
        let id = match existing {
            Some((id, last)) if at - last < history::REVISIT_WINDOW => {
                if !title.is_empty() {
                    self.run(
                        "UPDATE pages SET title=? WHERE id=?;",
                        &[Bound::Text(title), Bound::Int(id)],
                    );
                }
                self.exec("COMMIT;");
                return;
            }
            Some((id, _)) => {
                self.run(
                    "UPDATE pages SET title=CASE WHEN ?='' THEN title ELSE ? END, visit_count=visit_count+1, typed_count=typed_count+?, last_visit=? WHERE id=?;",
                    &[Bound::Text(title), Bound::Text(title), Bound::Int(typed_one), Bound::Real(at), Bound::Int(id)],
                );
                id
            }
            None => {
                self.run(
                    "INSERT INTO pages(profile, url, bare, host, title, visit_count, typed_count, last_visit) VALUES(?,?,?,?,?,1,?,?);",
                    &[
                        Bound::Text(profile),
                        Bound::Text(url),
                        Bound::Text(&bare),
                        Bound::Text(&host),
                        Bound::Text(title),
                        Bound::Int(typed_one),
                        Bound::Real(at),
                    ],
                );
                self.last_id()
            }
        };
        self.run(
            "INSERT INTO visits(page, time, typed) VALUES(?,?,?);",
            &[Bound::Int(id), Bound::Real(at), Bound::Int(typed_one)],
        );
        self.refresh_frecency(id, at);
        self.exec("COMMIT;");
    }

    /// The pages visited since `since` in the history at `from`, a copy that may be
    /// written to, beside those here: how many. A page in both keeps the larger counts,
    /// the later visit and its title here; a visit is there once, so that taking twice
    /// changes nothing. Its icons aren't taken, as nothing here shows them.
    pub fn take(&self, from: &Path, since: f64) -> Result<usize, String> {
        let db = self.db.as_ref().ok_or("the history here can't be opened")?;
        db.with_theirs(from, |db| {
            db.query(
                "INSERT INTO main.pages(profile, url, bare, host, title, visit_count, typed_count, last_visit, frecency)
                    SELECT profile, url, bare, host, title, visit_count, typed_count, last_visit, frecency
                    FROM theirs.pages WHERE last_visit>=?
                ON CONFLICT(profile, url) DO UPDATE SET
                    title=CASE WHEN title='' THEN excluded.title ELSE title END,
                    visit_count=MAX(visit_count, excluded.visit_count),
                    typed_count=MAX(typed_count, excluded.typed_count),
                    last_visit=MAX(last_visit, excluded.last_visit),
                    frecency=MAX(frecency, excluded.frecency);",
                &[Bound::Real(since)],
            )?;
            let pages = db.changes();
            db.query(
                "INSERT INTO main.visits(page, time, typed)
                    SELECT p.id, v.time, v.typed FROM theirs.visits v
                    JOIN theirs.pages t ON t.id=v.page
                    JOIN main.pages p ON p.profile=t.profile AND p.url=t.url
                    WHERE v.time>=?
                        AND NOT EXISTS (SELECT 1 FROM main.visits o WHERE o.page=p.id AND o.time=v.time);",
                &[Bound::Real(since)],
            )?;
            Ok(usize::try_from(pages).unwrap_or(0))
        })
    }

    fn refresh_frecency(&self, id: i64, now: f64) {
        let visits: Vec<f64> = self
            .rows(
                "SELECT time FROM visits WHERE page=? ORDER BY time DESC LIMIT 10;",
                &[Bound::Int(id)],
            )
            .iter()
            .map(|row| row[0].real())
            .collect();
        let counts = self
            .rows("SELECT visit_count, typed_count FROM pages WHERE id=?;", &[Bound::Int(id)])
            .first()
            .map_or((0, 0), |row| (row[0].int(), row[1].int()));
        let score = history::frecency(&visits, counts.0, counts.1, now);
        self.run("UPDATE pages SET frecency=? WHERE id=?;", &[Bound::Real(score), Bound::Int(id)]);
    }

    pub fn delete(&self, id: i64) {
        self.run("DELETE FROM pages WHERE id=?;", &[Bound::Int(id)]);
    }

    /// Every page of `host` (in `profile`, or every profile's).
    pub fn delete_site(&self, host: &str, profile: Option<&str>) {
        let host = host.to_lowercase();
        match profile {
            Some(profile) => self.run(
                "DELETE FROM pages WHERE host=? AND profile=?;",
                &[Bound::Text(&host), Bound::Text(profile)],
            ),
            None => self.run("DELETE FROM pages WHERE host=?;", &[Bound::Text(&host)]),
        }
    }

    /// Clear History: the visits since `start` (all, none) of `profile`
    /// (every profile's, none); a page left with no visit goes, the rest are
    /// ranked again.
    pub fn clear(&self, start: Option<f64>, profile: Option<&str>, now: f64) {
        self.exec("BEGIN IMMEDIATE;");
        let since = start.unwrap_or(f64::MIN);
        match profile {
            Some(profile) => self.run(
                "DELETE FROM visits WHERE time>=? AND page IN (SELECT id FROM pages WHERE profile=?);",
                &[Bound::Real(since), Bound::Text(profile)],
            ),
            None => self.run("DELETE FROM visits WHERE time>=?;", &[Bound::Real(since)]),
        }
        self.settle(now);
        self.exec("COMMIT;");
        if start.is_none() {
            self.exec("VACUUM;");
        }
    }

    /// Visits older than `cutoff` go (`browser.historyDays`).
    pub fn prune(&self, cutoff: f64, now: f64) {
        self.exec("BEGIN IMMEDIATE;");
        self.run("DELETE FROM visits WHERE time<?;", &[Bound::Real(cutoff)]);
        self.settle(now);
        self.exec("COMMIT;");
    }

    /// After visits went: pages without one gone, the rest's counts, last
    /// visit and frecency read again from what is left.
    fn settle(&self, now: f64) {
        self.run("DELETE FROM pages WHERE id NOT IN (SELECT DISTINCT page FROM visits);", &[]);
        self.run(
            "UPDATE pages SET visit_count=(SELECT COUNT(*) FROM visits WHERE page=pages.id),
                typed_count=(SELECT COUNT(*) FROM visits WHERE page=pages.id AND typed=1),
                last_visit=(SELECT MAX(time) FROM visits WHERE page=pages.id);",
            &[],
        );
        let ids: Vec<i64> =
            self.rows("SELECT id FROM pages;", &[]).iter().map(|row| row[0].int()).collect();
        for id in ids {
            self.refresh_frecency(id, now);
        }
    }

    fn entries(&self, sql: &str, values: &[Bound<'_>]) -> Vec<Entry> {
        self.rows(sql, values)
            .iter()
            .map(|row| Entry {
                id: row[0].int(),
                profile: row[1].text().unwrap_or_default(),
                url: row[2].text().unwrap_or_default(),
                title: row[3].text().unwrap_or_default(),
                visit_count: row[4].int(),
                typed_count: row[5].int(),
                last_visit: row[6].real(),
                frecency: row[7].real(),
            })
            .collect()
    }

    /// The address field's: pages matching every word typed — by FTS5 on
    /// titles and addresses, and those whose bare address starts with what
    /// was typed — in `profile` (every profile's, none), ranked.
    pub fn suggestions(
        &self,
        typed: &str,
        profile: Option<&str>,
        limit: usize,
        now: f64,
    ) -> Vec<Entry> {
        let words = history::words(typed);
        if words.is_empty() {
            return Vec::new();
        }
        let filter = if profile.is_some() { " AND p.profile=?" } else { "" };
        let mut found: HashMap<i64, Entry> = HashMap::new();
        if let Some(query) = history::fts_query(&words) {
            let mut values = vec![Bound::Text(&query)];
            values.extend(profile.map(Bound::Text));
            let sql = format!(
                "SELECT {COLUMNS} FROM pages_fts f JOIN pages p ON p.id=f.rowid WHERE pages_fts MATCH ?{filter} ORDER BY p.frecency DESC LIMIT 200;"
            );
            found.extend(self.entries(&sql, &values).into_iter().map(|it| (it.id, it)));
        }
        let prefix = history::bare(typed.to_lowercase().trim_matches(|it| it == ' ' || it == '\t'));
        if !prefix.is_empty() && !prefix.contains(' ') {
            let end = format!("{prefix}\u{10FFFF}");
            let mut values = vec![Bound::Text(&prefix), Bound::Text(&end)];
            values.extend(profile.map(Bound::Text));
            let sql = format!(
                "SELECT {COLUMNS} FROM pages p WHERE p.bare>=? AND p.bare<?{filter} ORDER BY p.frecency DESC LIMIT 50;"
            );
            found.extend(self.entries(&sql, &values).into_iter().map(|it| (it.id, it)));
        }
        let mut all: Vec<Entry> = found.into_values().collect();
        all.sort_by_key(|it| it.id);
        history::ranked(&all, typed, now, limit)
    }

    /// The History view's: newest first, `search` matching words (all, empty).
    pub fn recent(&self, profile: Option<&str>, search: &str, limit: usize) -> Vec<Entry> {
        let filter = if profile.is_some() { " AND p.profile=?" } else { "" };
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        if let Some(query) = history::fts_query(&history::words(search)) {
            let mut values = vec![Bound::Text(&query)];
            values.extend(profile.map(Bound::Text));
            values.push(Bound::Int(limit));
            let sql = format!(
                "SELECT {COLUMNS} FROM pages_fts f JOIN pages p ON p.id=f.rowid WHERE pages_fts MATCH ?{filter} ORDER BY p.last_visit DESC LIMIT ?;"
            );
            return self.entries(&sql, &values);
        }
        let mut values: Vec<Bound<'_>> = profile.map(Bound::Text).into_iter().collect();
        values.push(Bound::Int(limit));
        let sql = format!(
            "SELECT {COLUMNS} FROM pages p WHERE 1=1{filter} ORDER BY p.last_visit DESC LIMIT ?;"
        );
        self.entries(&sql, &values)
    }

    pub fn count(&self) -> i64 {
        self.rows("SELECT COUNT(*) FROM pages;", &[]).first().map_or(0, |row| row[0].int())
    }
}

fn open(file: &Path) -> io::Result<Connection> {
    let folder = file.parent().ok_or_else(|| io::Error::other("no folder"))?;
    let name = file.file_name().ok_or_else(|| io::Error::other("no name"))?;
    private_folder(folder)?;
    private_file(file)?;
    let real = fs::canonicalize(folder).map_or_else(|_| file.to_path_buf(), |it| it.join(name));
    Connection::open_existing(&real).map_err(io::Error::other)
}

#[cfg(unix)]
fn private_folder(folder: &Path) -> io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    fs::DirBuilder::new().recursive(true).mode(0o700).create(folder)?;
    fs::set_permissions(folder, fs::Permissions::from_mode(0o700))
}

#[cfg(not(unix))]
fn private_folder(folder: &Path) -> io::Result<()> {
    fs::create_dir_all(folder)
}

#[cfg(unix)]
fn private_file(file: &Path) -> io::Result<()> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let made = fs::File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32)
        .open(file)?;
    made.set_permissions(fs::Permissions::from_mode(0o600))
}

#[cfg(not(unix))]
fn private_file(file: &Path) -> io::Result<()> {
    if fs::symlink_metadata(file).is_ok_and(|it| it.is_symlink()) {
        return Err(io::Error::other("a link"));
    }
    fs::File::options().read(true).write(true).create(true).truncate(false).open(file).map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: f64 = 1_800_000_000.0;

    fn store() -> (tempfile::TempDir, HistoryStore) {
        let folder = tempfile::tempdir().expect("a folder");
        let store = HistoryStore::open(folder.path().join("history").join("BrowserHistory.sqlite"));
        assert!(store.is_open());
        (folder, store)
    }

    #[test]
    fn a_visit_again_within_the_window_is_one() {
        let (_folder, store) = store();
        store.record("https://a.test/", "", "default", false, NOW);
        store.record("https://a.test/", "A page", "default", false, NOW + 5.0);
        let all = store.recent(None, "", 10);
        assert_eq!(all.len(), 1);
        assert_eq!((all[0].title.as_str(), all[0].visit_count), ("A page", 1));
        store.record("https://a.test/", "", "default", true, NOW + 60.0);
        let all = store.recent(None, "", 10);
        assert_eq!(
            (all[0].title.as_str(), all[0].visit_count, all[0].typed_count),
            ("A page", 2, 1)
        );
        let expected = history::frecency(&[NOW + 60.0, NOW], 2, 1, NOW + 60.0);
        assert!((all[0].frecency - expected).abs() < 1e-9, "{}", all[0].frecency);
    }

    #[test]
    fn words_and_prefixes_find_pages() {
        let (_folder, store) = store();
        store.record("https://github.com/overcraft/overterm", "Overterm", "default", false, NOW);
        store.record("https://docs.rs/gpui", "gpui - Rust", "default", false, NOW - 100.0);
        store.record("https://www.github.com/zed", "Zed", "work", false, NOW - 200.0);
        let urls = |found: Vec<Entry>| found.into_iter().map(|it| it.url).collect::<Vec<_>>();
        assert_eq!(urls(store.suggestions("rust", None, 8, NOW)), ["https://docs.rs/gpui"]);
        assert_eq!(
            urls(store.suggestions("github.com/", None, 8, NOW)),
            ["https://github.com/overcraft/overterm", "https://www.github.com/zed"]
        );
        assert_eq!(
            urls(store.suggestions("git", Some("work"), 8, NOW)),
            ["https://www.github.com/zed"]
        );
        assert_eq!(urls(store.recent(None, "over", 10)), ["https://github.com/overcraft/overterm"]);
        assert!(store.suggestions(" ", None, 8, NOW).is_empty());
    }

    #[test]
    fn anothers_pages_come_beside_those_here() {
        let (folder, theirs) = store();
        theirs.record("https://both.test/", "Theirs", "default", true, NOW - 500.0);
        theirs.record("https://both.test/", "", "default", false, NOW - 100.0);
        theirs.record("https://only.test/", "Only", "work", false, NOW - 50.0);
        theirs.record("https://old.test/", "", "default", false, NOW - 9000.0);
        let from = fs::canonicalize(theirs.file()).unwrap();
        drop(theirs);
        let store = HistoryStore::open(folder.path().join("ours.sqlite"));
        store.record("https://both.test/", "Ours", "default", false, NOW);
        for _ in 0..2 {
            assert_eq!(store.take(&from, NOW - 8000.0), Ok(2));
            let all = store.recent(None, "", 10);
            let seen: Vec<_> = all
                .iter()
                .map(|it| (it.title.as_str(), it.visit_count, it.typed_count, it.last_visit))
                .collect();
            assert_eq!(seen, [("Ours", 2, 1, NOW), ("Only", 1, 0, NOW - 50.0)]);
            // Found by its words, as those here are.
            assert_eq!(store.recent(Some("work"), "only", 10).len(), 1);
            assert_eq!(store.rows("SELECT 1 FROM visits;", &[]).len(), 4);
        }
        fs::write(&from, "no history").unwrap();
        assert!(store.take(&from, 0.0).is_err());
        assert_eq!(store.count(), 2);
        // And it goes on.
        store.record("https://new.test/", "", "default", false, NOW);
        assert_eq!(store.count(), 3);
    }

    #[test]
    fn clearing_a_range_keeps_what_is_older() {
        let (_folder, store) = store();
        store.record("https://old.test/", "", "default", false, NOW - 7200.0);
        store.record("https://new.test/", "", "default", false, NOW - 60.0);
        store.record("https://both.test/", "", "default", false, NOW - 7200.0);
        store.record("https://both.test/", "", "default", false, NOW - 30.0);
        store.clear(Some(NOW - 3600.0), None, NOW);
        let all = store.recent(None, "", 10);
        let urls: Vec<_> = all.iter().map(|it| (it.url.as_str(), it.visit_count)).collect();
        assert_eq!(urls, [("https://both.test/", 1), ("https://old.test/", 1)]);
        assert_eq!(all[0].last_visit, NOW - 7200.0);
        // Only the profile asked for.
        store.record("https://w.test/", "", "work", false, NOW);
        store.clear(None, Some("default"), NOW);
        assert_eq!(store.count(), 1);
        store.clear(None, None, NOW);
        assert_eq!(store.count(), 0);
    }

    #[test]
    fn pruning_and_deleting() {
        let (_folder, store) = store();
        store.record("https://a.test/x", "", "default", false, NOW - 100.0 * 86_400.0);
        store.record("https://a.test/y", "", "default", false, NOW);
        store.record("https://b.test/", "", "default", false, NOW);
        store.prune(history::retention_cutoff(90, NOW), NOW);
        assert_eq!(store.count(), 2);
        store.delete_site("A.test", None);
        assert_eq!(store.count(), 1);
        let id = store.recent(None, "", 1)[0].id;
        store.delete(id);
        assert_eq!(store.count(), 0);
    }

    #[cfg(unix)]
    #[test]
    fn the_file_is_ours_alone() {
        use std::os::unix::fs::PermissionsExt;
        let (folder, store) = store();
        store.record("https://a.test/", "", "default", false, NOW);
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(store.file()), 0o600);
        assert_eq!(mode(&folder.path().join("history")), 0o700);
        // Never through a link.
        let link = folder.path().join("link.sqlite");
        std::os::unix::fs::symlink(store.file(), &link).unwrap();
        assert!(!HistoryStore::open(&link).is_open());
    }
}
