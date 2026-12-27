//! Whether a console's connection has a transaction open (DB-G8), read from
//! the statements run here where the server doesn't say: BEGIN or START
//! TRANSACTION opens one; COMMIT, END, ROLLBACK (not to a savepoint) ends it,
//! and on MySQL and MariaDB so does a statement that commits by itself.
//! Oracle's driver commits each statement, so nothing stays open. Swift's
//! `SQLTransactions`.

use std::sync::LazyLock;

use regex::Regex;

use crate::connection::Kind;
use crate::result::QueryResult;
use crate::sql;

/// The kinds whose consoles are watched.
pub const KINDS: [Kind; 6] =
    [Kind::Postgres, Kind::Redshift, Kind::Mysql, Kind::Mariadb, Kind::Sqlite, Kind::Duckdb];

/// PostgreSQL's question: inside a transaction, now() stays at its start.
pub const POSTGRES_PROBE: &str = "SELECT (now() <> statement_timestamp())::text";

/// What the statements run here say of the connection: a transaction open,
/// and — MySQL and MariaDB — whether any statement named autocommit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub open: bool,
    pub autocommit_touched: bool,
}

/// The state after `statements`, from `state` before them.
pub fn after(statements: &[String], state: State, kind: Kind) -> State {
    if kind == Kind::Oracle {
        return State::default();
    }
    let mysql = matches!(kind, Kind::Mysql | Kind::Mariadb);
    let mut state = state;
    for statement in statements {
        let text = sql::stripped(statement).to_uppercase();
        if mysql && names_autocommit(&text) {
            state.autocommit_touched = true;
        }
        let mut words = text.split(char::is_whitespace).filter(|it| !it.is_empty());
        let Some(first) = words.next().map(|it| it.trim_matches(';')) else { continue };
        let second = words.next().map(|it| it.trim_matches(';'));
        match first {
            "BEGIN" => state.open = true,
            "START" if second == Some("TRANSACTION") => state.open = true,
            "COMMIT" | "END" => state.open = false,
            // ROLLBACK TO [SAVEPOINT] x keeps the transaction.
            "ROLLBACK" | "ABORT" => {
                if second != Some("TO") {
                    state.open = false;
                }
            }
            // MySQL's and MariaDB's commit by themselves.
            "CREATE" | "ALTER" | "DROP" | "TRUNCATE" | "RENAME" | "GRANT" | "REVOKE" | "LOCK" => {
                if mysql {
                    state.open = false;
                }
            }
            _ => {
                // Autocommit named: this may have opened one. A SET never closes one.
                if mysql && state.autocommit_touched {
                    state.open = true;
                }
            }
        }
    }
    state
}

static AUTOCOMMIT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(^|[^A-Z0-9_$])AUTOCOMMIT([^A-Z0-9_$]|$)").expect("a pattern"));

/// Whether a statement (stripped, upper-cased) names autocommit anywhere
/// outside its strings and comments.
pub fn names_autocommit(text: &str) -> bool {
    AUTOCOMMIT.is_match(text)
}

/// The state after a run that stopped partway: `ran` answered, `uncertain`
/// failed — perhaps partly done — and is taken only where it keeps a
/// transaction open or autocommit named.
pub fn after_partial(ran: &[String], uncertain: Option<&str>, state: State, kind: Kind) -> State {
    let done = after(ran, state, kind);
    let Some(uncertain) = uncertain else { return done };
    let mut all = ran.to_vec();
    all.push(uncertain.to_string());
    let maybe = after(&all, state, kind);
    State {
        open: done.open || maybe.open,
        autocommit_touched: done.autocommit_touched || maybe.autocommit_touched,
    }
}

/// PostgreSQL's answer to [`POSTGRES_PROBE`]; `None` when it said nothing usable.
pub fn postgres_answer(result: &QueryResult) -> Option<bool> {
    let value = result.rows.first()?.first()?.as_deref()?;
    Some(value == "true" || value == "t")
}
