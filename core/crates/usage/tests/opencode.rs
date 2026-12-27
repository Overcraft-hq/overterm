//! opencode's conversations out of a database that is made as it makes its own, by
//! the first version and by the second.

use futures::executor::block_on;
use overterm_database::driver::Driver;
use overterm_database_sqlite::{SqliteConfig, SqliteDriver};
use overterm_usage::opencode::{self, Kept, Rows};

/// `packages/opencode/src/session/session.sql.ts`, of the columns that count.
const FIRST: &str = "
    CREATE TABLE session (id text PRIMARY KEY, parent_id text, directory text NOT NULL,
        title text NOT NULL, time_updated integer NOT NULL, time_archived integer);
    CREATE TABLE message (id text PRIMARY KEY, session_id text NOT NULL,
        time_created integer NOT NULL, data text NOT NULL);
    CREATE TABLE part (id text PRIMARY KEY, message_id text NOT NULL,
        time_created integer NOT NULL, data text NOT NULL);";

/// `packages/core/src/session/sql.ts`, of version 2.6.7.
const SECOND: &str = "
    CREATE TABLE session_v2 (id text PRIMARY KEY, parent_id text, directory text NOT NULL,
        title text, time_updated integer NOT NULL, time_archived integer);
    CREATE TABLE session_message (id text PRIMARY KEY, session_id text NOT NULL,
        type text NOT NULL, seq integer NOT NULL, data text NOT NULL);";

struct Database(SqliteDriver);

impl Database {
    fn made(by: &[&str]) -> Self {
        let config = SqliteConfig { path: ":memory:".into(), read_only: false };
        let driver = SqliteDriver::new(config);
        block_on(driver.connect()).unwrap();
        let it = Self(driver);
        by.iter().for_each(|sql| it.run(sql));
        it
    }

    fn run(&self, sql: &str) {
        for statement in sql.split(';').filter(|it| !it.trim().is_empty()) {
            block_on(self.0.execute(statement, 1)).unwrap();
        }
    }

    fn ask(&self, sql: &str, most: usize) -> Option<Rows> {
        Some(block_on(self.0.execute(sql, most)).ok()?.rows)
    }

    fn list(&self, folders: &[&str], most: usize) -> (Vec<Kept>, bool) {
        let folders: Vec<String> = folders.iter().map(|&it| it.to_owned()).collect();
        opencode::list(&folders, most, |sql, most| self.ask(sql, most)).unwrap()
    }

    /// What is listed, by its words.
    fn words(&self, folders: &[&str]) -> Vec<String> {
        let words = |it: Kept| format!("{:?} {:?}", it.title, it.request).replace("Some", "");
        self.list(folders, 60).0.into_iter().map(words).collect()
    }

    fn first(&self, id: &str, folder: &str, title: &str, at: u64) {
        let folder = folder.replace('\'', "''");
        self.run(&format!(
            "INSERT INTO session VALUES ('ses_{id}', NULL, '{folder}', '{title}', {at}, NULL)"
        ));
    }

    /// Something said in one of the first version, in parts that are typed or added.
    fn said(&self, id: &str, at: u64, role: &str, parts: &[(&str, bool)]) {
        self.run(&format!(
            "INSERT INTO message VALUES ('m{id}{at}', 'ses_{id}', {at}, '{{\"role\": \"{role}\"}}')"
        ));
        for (n, (text, is_added)) in parts.iter().enumerate() {
            self.run(&format!(
                "INSERT INTO part VALUES ('p{id}{at}{n}', 'm{id}{at}', {at}{n}, \
                '{{\"type\": \"text\", \"text\": \"{text}\", \"synthetic\": {is_added}}}')"
            ));
        }
    }
}

#[test]
fn the_first_versions() {
    let db = Database::made(&[FIRST]);
    db.first("a", "/src/shop", "Fix the login", 1_798_000_000_000);
    db.said("a", 1, "user", &[("the login is broken", false)]);
    db.said("a", 2, "assistant", &[("I look at it", false)]);
    db.said("a", 3, "user", &[("a file of it", true), ("and the docs", false)]);
    db.said("a", 4, "assistant", &[("done", false)]);
    db.first("b", "/src/shop/api", "New session - 2026-12-27T10:00:00.000Z", 1_798_000_001_000);
    db.said("b", 5, "user", &[("token=hunter2hunter2", false)]);
    // With nothing in it, put away, an agent's, and those of other folders.
    db.first("c", "/src/shop", "New session - 2026-12-27T10:00:00.000Z", 1_798_000_002_000);
    db.first("d", "/src/shop", "Put away", 1_798_000_002_000);
    db.run("UPDATE session SET time_archived = 5 WHERE id = 'ses_d'");
    db.first("e", "/src/shop", "An agent''s", 1_798_000_002_000);
    db.run("UPDATE session SET parent_id = 'ses_a' WHERE id = 'ses_e'");
    db.first("f", "/src/shop-old", "Beside it", 1_798_000_002_000);
    db.first("g", "/src/sh_p", "Any letter", 1_798_000_002_000);

    let shop = [r#"None ("token=••••••")"#, r#"("Fix the login") ("and the docs")"#];
    assert_eq!(db.words(&["/src/shop"]), shop);
    assert_eq!(db.words(&["/src/shop/"]), shop);
    assert_eq!(db.words(&["/src/sh_p"]), [r#"("Any letter") None"#]);
    assert_eq!(db.words(&["/src/none", "/src/shop/api"]).len(), 1);
    assert_eq!(db.words(&["/"]).len(), 4);
    let (found, _) = db.list(&["/src/shop"], 60);
    assert_eq!((found[1].id.as_str(), found[1].folder.as_str()), ("ses_a", "/src/shop"));
    assert_eq!(found[1].updated.as_second(), 1_798_000_000);
}

#[test]
fn the_second_versions_and_no_longer_the_firsts() {
    let db = Database::made(&[FIRST, SECOND]);
    // Taken over, and since then gone.
    db.first("old", "/src/shop", "Not there any more", 1_798_000_009_000);
    db.run(
        "INSERT INTO session_v2 VALUES ('ses_a', NULL, '/src/shop', NULL, 1798000000000, NULL);
        INSERT INTO session_message VALUES ('m1', 'ses_a', 'user', 1, '{\"text\": \"one\"}');
        INSERT INTO session_message VALUES ('m2', 'ses_a', 'user', 5, '{\"text\": \"two\"}');
        INSERT INTO session_message VALUES ('m3', 'ses_a', 'synthetic', 6, '{\"text\": \"x\"}');
        INSERT INTO session_v2 VALUES ('ses_b', NULL, 'C:/Src/web/app', 'Web', 1798000000000, 5);
        INSERT INTO session_v2 VALUES ('ses_c', NULL, 'C:/Src/web/app', 'Web', 1798000000000, NULL)",
    );
    assert_eq!(db.words(&["/src/shop"]), [r#"None ("two")"#]);
    assert_eq!(db.words(&[r"c:\src\web"]), [r#"("Web") None"#]);
}

#[test]
fn a_folder_is_a_text_and_no_statement() {
    let db = Database::made(&[FIRST]);
    let folder = "/src/ann's') OR 1=1 --";
    db.first("a", folder, "Own", 1);
    db.first("b", "/src/other", "Other", 1);
    assert_eq!(db.words(&[folder]), [r#"("Own") None"#]);
    assert_eq!(db.words(&["/src/'"]).len(), 0);
}

#[test]
fn a_page_says_whether_there_are_older_ones() {
    let db = Database::made(&[FIRST]);
    (1..=5).for_each(|n| db.first(&n.to_string(), "/src/shop", &n.to_string(), n));
    let page = |most| {
        let (found, has_more) = db.list(&["/src/shop"], most);
        let titles: Vec<String> = found.into_iter().filter_map(|it| it.title).collect();
        (titles.join(" "), has_more)
    };
    assert_eq!(page(2), ("5 4".to_owned(), true));
    assert_eq!(page(5), ("5 4 3 2 1".to_owned(), false));
}

#[test]
fn another_versions_database_is_none_of_ours() {
    let db = Database::made(&["CREATE TABLE conversation (id text)"]);
    let folders = ["/src/shop".to_owned()];
    assert_eq!(opencode::list(&folders, 5, |sql, most| db.ask(sql, most)), None);
}
