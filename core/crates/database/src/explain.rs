//! Explain (Swift's `SQLExplain`): a statement's plan asked of its engine,
//! the statement itself never run — but by Analyze, which runs it to time it,
//! and so only for a statement that reads. Where the engine has no Analyze
//! its plan is asked without, and that is said.

use crate::connection::Kind;
use crate::console::kind::only_reads;

/// What Explain sends, and what it says beside the plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub statement: String,
    pub note: Option<String>,
}

/// The plan's statement for `sql`; why not, where it can't be asked.
pub fn plan(kind: Kind, sql: &str, analyze: bool) -> Result<Plan, String> {
    let sql = sql.trim().trim_end_matches(';').trim_end();
    if sql.is_empty() {
        return Err("There is no statement at the caret to explain.".into());
    }
    if analyze && !only_reads(kind, sql) {
        return Err("Analyze runs the statement to time it: only a statement that reads.".into());
    }
    let plain = |verb: &str| Plan { statement: format!("{verb} {sql}"), note: None };
    Ok(match (kind, analyze) {
        (Kind::Sqlite, false) => plain("EXPLAIN QUERY PLAN"),
        (Kind::Sqlite, true) => Plan {
            statement: format!("EXPLAIN QUERY PLAN {sql}"),
            note: Some("SQLite has no Analyze: its plan, without times.".into()),
        },
        (Kind::Postgres | Kind::Redshift, false) => plain("EXPLAIN"),
        (Kind::Postgres, true) => plain("EXPLAIN ANALYZE"),
        (Kind::Redshift, true) => Plan {
            statement: format!("EXPLAIN {sql}"),
            note: Some("Redshift has no Analyze: its plan, without times.".into()),
        },
        (Kind::Mysql | Kind::Mariadb | Kind::Duckdb, false) => plain("EXPLAIN"),
        (Kind::Mysql | Kind::Duckdb, true) => plain("EXPLAIN ANALYZE"),
        (Kind::Mariadb, true) => plain("ANALYZE"),
        (Kind::Clickhouse, false) => plain("EXPLAIN"),
        (Kind::Clickhouse, true) => Plan {
            statement: format!("EXPLAIN PIPELINE {sql}"),
            note: Some("ClickHouse has no Analyze: its pipeline, without times.".into()),
        },
        (kind, _) => return Err(format!("{} has no plan to show.", kind.title())),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plan_never_runs_a_write() {
        let plan = plan(Kind::Sqlite, "DELETE FROM t;", false).unwrap();
        assert_eq!(plan.statement, "EXPLAIN QUERY PLAN DELETE FROM t");
        assert!(super::plan(Kind::Postgres, "DELETE FROM t", true).is_err());
        assert_eq!(
            super::plan(Kind::Postgres, "SELECT 1", true).unwrap().statement,
            "EXPLAIN ANALYZE SELECT 1"
        );
    }

    #[test]
    fn sqlite_says_it_has_no_analyze() {
        let plan = plan(Kind::Sqlite, "SELECT * FROM t", true).unwrap();
        assert_eq!(plan.statement, "EXPLAIN QUERY PLAN SELECT * FROM t");
        assert!(plan.note.unwrap().contains("no Analyze"));
        assert!(super::plan(Kind::Redis, "GET a", false).is_err());
        assert!(super::plan(Kind::Sqlite, " ; ", false).is_err());
    }
}
