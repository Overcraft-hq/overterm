//! `overterm_database::server_text` against what Swift answered
//! (`Tests/Answers/database/server-text`, `DatabaseServerTextAnswerTests`).

use overterm_database::monitoring::{
    LockWait, MonitorGap, ServerFact, ServerOverview, Session, SizeEntry, Sizes, SlowQuery,
};
use overterm_database::server_text;
use serde_json::{Value, json};

fn text(value: &Value, key: &str) -> Option<String> {
    value[key].as_str().map(str::to_owned)
}

fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

fn whole(value: &Value, key: &str) -> usize {
    usize::try_from(value[key].as_u64().unwrap()).unwrap()
}

fn entry(it: &Value) -> SizeEntry {
    SizeEntry {
        name: text(it, "name").unwrap(),
        schema: text(it, "schema"),
        bytes: it["bytes"].as_i64().unwrap(),
        detail: text(it, "detail"),
        unit: text(it, "unit"),
    }
}

fn session(it: &Value) -> Session {
    Session {
        id: text(it, "id").unwrap(),
        user: text(it, "user"),
        database: text(it, "database"),
        client: text(it, "client"),
        state: text(it, "state"),
        statement: text(it, "statement"),
        seconds: it["seconds"].as_f64(),
        waiting: text(it, "waiting"),
        is_own: it["own"].as_bool().unwrap_or(false),
        ..Session::default()
    }
}

fn query(it: &Value) -> SlowQuery {
    SlowQuery {
        id: text(it, "statement").unwrap(),
        statement: text(it, "statement").unwrap(),
        calls: it["calls"].as_i64().unwrap(),
        total: it["total"].as_f64().unwrap(),
        mean: it["mean"].as_f64().unwrap(),
        rows: it["rows"].as_i64(),
        database: text(it, "database"),
        user: None,
        detail: text(it, "detail"),
    }
}

fn wait(it: &Value) -> LockWait {
    LockWait {
        waiting: text(it, "waiting").unwrap(),
        waiting_user: text(it, "waitingUser"),
        waiting_statement: text(it, "waitingStatement"),
        blocking: text(it, "blocking").unwrap(),
        blocking_user: text(it, "blockingUser"),
        blocking_statement: text(it, "blockingStatement"),
        lock: text(it, "lock"),
        seconds: it["seconds"].as_f64(),
    }
}

#[test]
fn a_servers_page_reads_as_swifts() {
    overterm_answers::load("database", "server-text").check(|input| {
        let said = if let Some(gap) = input.get("gap") {
            server_text::gap(&MonitorGap {
                reason: text(gap, "reason").unwrap(),
                fix: text(gap, "fix"),
            })
        } else if let Some(overview) = input.get("overview") {
            let facts = list(&overview["facts"])
                .iter()
                .map(|it| {
                    ServerFact::new(
                        it["title"].as_str().unwrap(),
                        text(it, "value").unwrap(),
                        text(it, "detail"),
                    )
                })
                .collect();
            let notes =
                list(&overview["notes"]).iter().map(|it| it.as_str().unwrap().to_owned()).collect();
            server_text::overview(&ServerOverview { facts, notes, measures: Vec::new() })
        } else if let Some(sizes) = input.get("sizes") {
            let entries = |key: &str| list(&sizes[key]).iter().map(entry).collect();
            let read = Sizes {
                databases: entries("databases"),
                tables: entries("tables"),
                indexes: entries("indexes"),
                notes: list(&sizes["notes"])
                    .iter()
                    .map(|it| it.as_str().unwrap().to_owned())
                    .collect(),
            };
            server_text::sizes(&read, whole(input, "limit"))
        } else if let Some(activity) = input.get("activity") {
            let sessions: Vec<Session> = list(activity).iter().map(session).collect();
            server_text::activity(&sessions, whole(input, "total"), whole(input, "limit"))
        } else if let Some(slow) = input.get("slow") {
            let queries: Vec<SlowQuery> = list(slow).iter().map(query).collect();
            server_text::slow_queries(
                &queries,
                input["byMean"].as_bool().unwrap(),
                whole(input, "limit"),
            )
        } else {
            let waits: Vec<LockWait> = list(&input["locks"]).iter().map(wait).collect();
            server_text::locks(&waits)
        };
        json!(said)
    });
}
