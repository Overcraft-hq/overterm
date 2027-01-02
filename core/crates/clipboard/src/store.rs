//! The clipboard history on disk (Swift's `ClipboardStore`, `ClipItem`): one
//! SQLite file, made 0600 before SQLite opens it — its journal takes the
//! file's mode — in a 0700 folder, never through a link, deleted rows zeroed
//! (`secure_delete`). Signalbox's table, with `secret` beside it. A search
//! looks only at items that aren't secret: typing a guess never finds a
//! hidden one.
//!
//! Every call is made by one owner at a time (the history's own thread).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use overterm_database_sqlite::file::{Bound, Cell, Connection};

use crate::ClipKind;

/// One item of the history.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipItem {
    pub id: i64,
    pub kind: ClipKind,
    /// The text, a link, a colour, a file's name; an image's summary.
    pub text: String,
    pub app: String,
    pub app_name: String,
    pub pinned: bool,
    /// Kept only because Settings ▸ Clipboard keeps copies that look secret:
    /// marked with a lock and hidden until shown.
    pub secret: bool,
    /// Seconds since 1970.
    pub created_at: i64,
}

/// Its name in the app's own folder.
pub const FILE: &str = "clipboard-history.sqlite";

const TABLE: &str = "CREATE TABLE IF NOT EXISTS clips(
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    kind TEXT NOT NULL,
    text TEXT,
    image BLOB,
    app TEXT,
    app_name TEXT,
    pinned INTEGER NOT NULL DEFAULT 0,
    secret INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL
);";

const COLUMNS: &str = "id, kind, text, app, app_name, pinned, secret, created_at";

/// The history's file, open or not.
pub struct ClipboardStore {
    file: PathBuf,
    db: Option<Connection>,
}

impl ClipboardStore {
    /// The file at `file`, made when it isn't there. One that can't be made
    /// or opened leaves the store closed: every call then does nothing.
    pub fn open(file: impl Into<PathBuf>) -> ClipboardStore {
        let file = file.into();
        let db = open(&file).ok();
        if let Some(db) = &db {
            let _ = db.exec("PRAGMA secure_delete = ON;");
            let _ = db.exec(TABLE);
        }
        ClipboardStore { file, db }
    }

    pub fn file(&self) -> &Path {
        &self.file
    }

    /// Whether the file opened.
    pub fn is_open(&self) -> bool {
        self.db.is_some()
    }

    fn rows(&self, sql: &str, values: &[Bound<'_>]) -> Vec<Vec<Cell>> {
        self.db.as_ref().and_then(|db| db.query(sql, values).ok()).unwrap_or_default()
    }

    /// Whether it ran to its end.
    fn run(&self, sql: &str, values: &[Bound<'_>]) -> bool {
        self.db.as_ref().is_some_and(|db| db.query(sql, values).is_ok())
    }

    // Writing.

    /// The newest item's text, to skip a copy made twice in a row.
    pub fn last_text(&self) -> Option<String> {
        let rows = self
            .rows("SELECT text FROM clips WHERE kind != 'image' ORDER BY id DESC LIMIT 1;", &[]);
        rows.first().and_then(|row| row[0].text())
    }

    pub fn insert_text(
        &self,
        text: &str,
        kind: ClipKind,
        app: &str,
        app_name: &str,
        secret: bool,
        at: i64,
    ) -> bool {
        self.run(
            "INSERT INTO clips(kind, text, app, app_name, pinned, secret, created_at) VALUES(?,?,?,?,0,?,?);",
            &[
                Bound::Text(kind.name()),
                Bound::Text(text),
                Bound::Text(app),
                Bound::Text(app_name),
                Bound::Int(i64::from(secret)),
                Bound::Int(at),
            ],
        )
    }

    pub fn insert_image(
        &self,
        png: &[u8],
        summary: &str,
        app: &str,
        app_name: &str,
        secret: bool,
        at: i64,
    ) -> bool {
        self.run(
            "INSERT INTO clips(kind, text, image, app, app_name, pinned, secret, created_at) VALUES('image',?,?,?,?,0,?,?);",
            &[
                Bound::Text(summary),
                Bound::Blob(png),
                Bound::Text(app),
                Bound::Text(app_name),
                Bound::Int(i64::from(secret)),
                Bound::Int(at),
            ],
        )
    }

    /// The items of the history at `from`, a copy that may be written to, beside those
    /// here: how many. Each keeps its pin, its mark and its moment; those that are marked
    /// secret come only with `secrets`. One that is here already isn't taken twice.
    pub fn take(&self, from: &Path, secrets: bool) -> Result<usize, String> {
        let db = self.db.as_ref().ok_or("the history here can't be opened")?;
        db.with_theirs(from, |db| {
            let last = db.query("SELECT ifnull(MAX(id), 0) FROM main.clips;", &[])?;
            let last = last.first().map_or(0, |row| row[0].int());
            db.query(
                "INSERT INTO main.clips(kind, text, image, app, app_name, pinned, secret, created_at)
                    SELECT kind, text, image, app, app_name, pinned, secret, created_at
                    FROM theirs.clips
                    WHERE (secret=0 OR ?) AND (kind, ifnull(text, ''), created_at) NOT IN
                        (SELECT kind, ifnull(text, ''), created_at FROM main.clips)
                    ORDER BY id;",
                &[Bound::Int(i64::from(secrets))],
            )?;
            let count = db.changes();
            if last > 0 && count > 0 {
                // The list and its limits go by the number, so all are numbered again by
                // when they were copied. Past every number there was: one that the panel
                // still shows by its old number is then nobody's, never another item.
                db.query(
                    "UPDATE main.clips SET id=n.at FROM
                        (SELECT id AS was, (SELECT MAX(id) FROM main.clips)
                            + row_number() OVER (ORDER BY created_at, id) AS at FROM main.clips) AS n
                        WHERE clips.id=n.was;",
                    &[],
                )?;
            }
            Ok(usize::try_from(count).unwrap_or(0))
        })
    }

    pub fn set_pinned(&self, id: i64, pinned: bool) {
        self.run(
            "UPDATE clips SET pinned=? WHERE id=?;",
            &[Bound::Int(i64::from(pinned)), Bound::Int(id)],
        );
    }

    pub fn delete(&self, id: i64) {
        self.run("DELETE FROM clips WHERE id=?;", &[Bound::Int(id)]);
    }

    /// What isn't pinned (Signalbox's Clear).
    pub fn clear_unpinned(&self) {
        self.run("DELETE FROM clips WHERE pinned=0;", &[]);
    }

    /// Every item kept because it looked secret, pinned or not: how many.
    pub fn delete_secrets(&self) -> usize {
        self.run("DELETE FROM clips WHERE secret=1;", &[]);
        self.db.as_ref().map_or(0, |db| usize::try_from(db.changes()).unwrap_or(0))
    }

    /// Everything, then the file's free pages given back.
    pub fn delete_all(&self) {
        self.run("DELETE FROM clips;", &[]);
        if let Some(db) = &self.db {
            let _ = db.exec("VACUUM;");
        }
    }

    /// The oldest unpinned items past `max_items`, and those older than
    /// `retention_days` (0: no age limit). Pinned ones are never dropped.
    pub fn enforce_limits(&self, max_items: i64, retention_days: i64, now: i64) {
        if retention_days > 0 {
            let cutoff = now - retention_days * 86_400;
            self.run("DELETE FROM clips WHERE pinned=0 AND created_at < ?;", &[Bound::Int(cutoff)]);
        }
        if max_items > 0 {
            self.run(
                "DELETE FROM clips WHERE pinned=0 AND id NOT IN (SELECT id FROM clips WHERE pinned=0 ORDER BY id DESC LIMIT ?);",
                &[Bound::Int(max_items)],
            );
        }
    }

    // Reading.

    /// Pinned first, then newest first. A search looks in the text and the
    /// app's name of items that aren't secret only.
    pub fn recent(&self, limit: i64, query: &str) -> Vec<ClipItem> {
        let query = query.trim_matches(is_space);
        let rows = if query.is_empty() {
            self.rows(
                &format!("SELECT {COLUMNS} FROM clips ORDER BY pinned DESC, id DESC LIMIT ?;"),
                &[Bound::Int(limit)],
            )
        } else {
            let escaped = query.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_");
            let pattern = format!("%{escaped}%");
            self.rows(
                &format!(
                    "SELECT {COLUMNS} FROM clips WHERE secret=0 AND (text LIKE ? ESCAPE '\\' OR app_name LIKE ? ESCAPE '\\') ORDER BY pinned DESC, id DESC LIMIT ?;"
                ),
                &[Bound::Text(&pattern), Bound::Text(&pattern), Bound::Int(limit)],
            )
        };
        rows.iter().map(|row| item(row)).collect()
    }

    /// An image's bytes; none for one with none.
    pub fn image_data(&self, id: i64) -> Option<Vec<u8>> {
        let rows = self.rows("SELECT image FROM clips WHERE id=?;", &[Bound::Int(id)]);
        match rows.first().map(|row| &row[0]) {
            Some(Cell::Blob(bytes) | Cell::Text(bytes)) if !bytes.is_empty() => Some(bytes.clone()),
            _ => None,
        }
    }

    pub fn count(&self, secret_only: bool) -> usize {
        let sql = if secret_only {
            "SELECT COUNT(*) FROM clips WHERE secret=1;"
        } else {
            "SELECT COUNT(*) FROM clips;"
        };
        self.rows(sql, &[]).first().map_or(0, |row| usize::try_from(row[0].int()).unwrap_or(0))
    }
}

fn item(row: &[Cell]) -> ClipItem {
    let text = |at: usize| row[at].text().unwrap_or_default();
    ClipItem {
        id: row[0].int(),
        kind: ClipKind::from_name(&text(1)).unwrap_or(ClipKind::Text),
        text: text(2),
        app: text(3),
        app_name: text(4),
        pinned: row[5].int() == 1,
        secret: row[6].int() == 1,
        created_at: row[7].int(),
    }
}

/// Foundation's `CharacterSet.whitespaces`: a tab and the space separators.
fn is_space(c: char) -> bool {
    c.is_whitespace() && !matches!(c, '\n'..='\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

/// The folder made 0700, the file made 0600 from its first byte — never by
/// SQLite with the umask's mode, never through a link —, then opened by its
/// folder's real path: `SQLITE_OPEN_NOFOLLOW` refuses a link anywhere in
/// the path, and a home or a temporary folder is often behind one.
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

    /// Deleted rows are zeroed, not only unlinked from the tree.
    #[test]
    fn secure_delete_is_on() {
        let folder = tempfile::tempdir().expect("a folder");
        let store = ClipboardStore::open(folder.path().join("history/clipboard.sqlite"));
        assert!(store.is_open());
        let on =
            store.db.as_ref().expect("open").query("PRAGMA secure_delete;", &[]).expect("asked");
        assert_eq!(on, vec![vec![Cell::Int(1)]]);
    }

    #[test]
    fn anothers_items_come_between_those_here() {
        let folder = tempfile::tempdir().expect("a folder");
        let theirs = ClipboardStore::open(folder.path().join("theirs/history.sqlite"));
        let copy = |store: &ClipboardStore, text: &str, secret, at| {
            assert!(store.insert_text(text, ClipKind::Text, "app", "App", secret, at));
        };
        copy(&theirs, "first", false, 10);
        copy(&theirs, "hidden", true, 20);
        copy(&theirs, "both", false, 30);
        assert!(theirs.insert_image(&[1, 2], "2 × 1", "app", "App", false, 50));
        theirs.set_pinned(1, true);
        let from = fs::canonicalize(theirs.file()).expect("real");
        drop(theirs);
        // As they were, where there was none.
        let store = ClipboardStore::open(folder.path().join("none.sqlite"));
        assert_eq!(store.take(&from, true), Ok(4));
        let all = store.recent(10, "");
        let seen: Vec<_> = all.iter().map(|it| (it.text.as_str(), it.pinned, it.secret)).collect();
        let theirs = [
            ("first", true, false),
            ("2 × 1", false, false),
            ("both", false, false),
            ("hidden", false, true),
        ];
        assert_eq!(seen, theirs);
        assert_eq!(store.image_data(all[1].id), Some(vec![1, 2]));

        let store = ClipboardStore::open(folder.path().join("ours.sqlite"));
        copy(&store, "both", false, 30);
        copy(&store, "ours", false, 40);
        let before: Vec<i64> = store.recent(10, "").iter().map(|it| it.id).collect();
        assert_eq!(store.take(&from, false), Ok(2));
        let all = store.recent(10, "");
        let seen: Vec<_> = all.iter().map(|it| it.text.as_str()).collect();
        assert_eq!(seen, ["first", "2 × 1", "ours", "both"]);
        assert!(all.iter().all(|it| !before.contains(&it.id)));
        assert_eq!(store.take(&from, false), Ok(0));
        // The next one is the newest.
        copy(&store, "next", false, 60);
        assert_eq!(store.last_text().as_deref(), Some("next"));
        assert_eq!(store.recent(10, "")[1].text, "next");
    }

    /// A link where the file goes is refused, and what it points at is left
    /// as it was.
    #[cfg(unix)]
    #[test]
    fn a_link_is_never_followed() {
        let folder = tempfile::tempdir().expect("a folder");
        let elsewhere = folder.path().join("theirs");
        fs::write(&elsewhere, b"theirs").expect("written");
        let file = folder.path().join("clipboard.sqlite");
        std::os::unix::fs::symlink(&elsewhere, &file).expect("linked");
        let store = ClipboardStore::open(&file);
        assert!(!store.is_open());
        assert!(!store.insert_text("x", ClipKind::Text, "", "", false, 0));
        assert_eq!(store.recent(10, ""), vec![]);
        assert_eq!(fs::read(&elsewhere).expect("read"), b"theirs");
    }
}
