//! What a console's text is to its connection, by its kind: SQL statements
//! ended by `;`, Redis commands a line, the mongo shell's statements, a
//! search request, an observability query, or a kind's own language.
//! Everything that splits, checks or names a statement asks this. Swift's
//! `DatabaseKind` routing (`statements`, `verb`, `onlyReads`, `agentReads`,
//! `danger`, `subject`) and `consoleText`.

use std::ops::Range;

use crate::connection::Kind;
use crate::console::{
    connect, cypher, duck, dynamo, influx, kafka, ksql, mongo, oracle, rabbit, search,
};
use crate::result::QueryResult;
use crate::{observability, redis, sql};

/// The kinds with a console language of their own (Swift's `consoleText`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Own {
    Dynamo,
    Influx,
    Cypher,
    Rabbit,
    Oracle,
    Duck,
    Kafka,
    Connect,
    Ksql,
}

/// Its own console language; `None` for SQL, Redis, MongoDB, search and the
/// observability kinds.
pub fn own(kind: Kind) -> Option<Own> {
    Some(match kind {
        Kind::Dynamodb => Own::Dynamo,
        Kind::Influxdb => Own::Influx,
        Kind::Neo4j => Own::Cypher,
        Kind::Rabbitmq => Own::Rabbit,
        Kind::Oracle => Own::Oracle,
        Kind::Duckdb => Own::Duck,
        Kind::Kafka => Own::Kafka,
        Kind::KafkaConnect => Own::Connect,
        Kind::Ksqldb => Own::Ksql,
        _ => return None,
    })
}

impl Own {
    pub fn statements(self, text: &str) -> Vec<Range<usize>> {
        match self {
            Own::Dynamo | Own::Duck | Own::Ksql => sql::statements(text),
            Own::Influx => influx::statements(text),
            Own::Cypher => cypher::statements(text),
            Own::Rabbit => rabbit::statements(text),
            Own::Oracle => oracle::statements(text),
            Own::Kafka => kafka::statements(text),
            Own::Connect => connect::statements(text),
        }
    }

    /// The statement the caret is in — or, between two, the one it just left.
    pub fn statement_at(self, caret: usize, text: &str) -> Option<Range<usize>> {
        let all = self.statements(text);
        if let Some(inside) = all.iter().find(|it| caret >= it.start && caret <= it.end) {
            return Some(inside.clone());
        }
        all.iter().rev().find(|it| it.end <= caret).or(all.first()).cloned()
    }

    pub fn verb(self, statement: &str) -> String {
        match self {
            Own::Dynamo | Own::Duck => sql::verb(statement),
            Own::Influx => influx::verb(statement),
            Own::Cypher => cypher::verb(statement),
            Own::Rabbit => rabbit::verb(statement),
            Own::Oracle => oracle::verb(statement),
            Own::Kafka => kafka::verb(statement),
            Own::Connect => connect::verb(statement),
            Own::Ksql => ksql::verb(statement),
        }
    }

    pub fn only_reads(self, statement: &str) -> bool {
        match self {
            Own::Dynamo => dynamo::only_reads(statement),
            Own::Duck => duck::only_reads(statement),
            Own::Influx => influx::only_reads(statement),
            Own::Cypher => cypher::only_reads(statement),
            Own::Rabbit => rabbit::only_reads(statement),
            Own::Oracle => oracle::only_reads(statement),
            Own::Kafka => kafka::only_reads(statement),
            Own::Connect => connect::only_reads(statement),
            Own::Ksql => ksql::only_reads(statement),
        }
    }

    pub fn agent_reads(self, statement: &str) -> bool {
        match self {
            Own::Dynamo => dynamo::agent_reads(statement),
            Own::Duck => duck::agent_reads(statement),
            Own::Influx => influx::agent_reads(statement),
            Own::Cypher => cypher::agent_reads(statement),
            Own::Rabbit => rabbit::agent_reads(statement),
            Own::Oracle => oracle::agent_reads(statement),
            Own::Kafka => kafka::agent_reads(statement),
            Own::Connect => connect::agent_reads(statement),
            Own::Ksql => ksql::agent_reads(statement),
        }
    }

    pub fn danger(self, statement: &str) -> Option<String> {
        match self {
            Own::Dynamo => dynamo::danger(statement),
            Own::Duck => sql::danger(statement),
            Own::Influx => influx::danger(statement),
            Own::Cypher => cypher::danger(statement),
            Own::Rabbit => rabbit::danger(statement),
            Own::Oracle => oracle::danger(statement),
            Own::Kafka => kafka::danger(statement),
            Own::Connect => connect::danger(statement),
            Own::Ksql => ksql::danger(statement),
        }
    }

    pub fn subject(self, statement: &str) -> Option<String> {
        match self {
            Own::Dynamo => dynamo::subject(statement),
            Own::Duck => duck::subject(statement),
            Own::Influx => influx::subject(statement),
            Own::Cypher => cypher::subject(statement),
            Own::Rabbit => rabbit::subject(statement),
            Own::Oracle => oracle::subject(statement),
            Own::Kafka => kafka::subject(statement),
            Own::Connect => connect::subject(statement),
            Own::Ksql => ksql::subject(statement),
        }
    }

    /// The name a statement is confirmed by typing.
    pub fn typed_name(self, statement: &str) -> Option<String> {
        match self {
            Own::Kafka => kafka::typed_name(statement),
            Own::Connect => connect::typed_name(statement),
            _ => None,
        }
    }

    /// What is run and shown before a statement is asked.
    pub fn preview(self, statement: &str) -> Option<String> {
        match self {
            Own::Kafka => kafka::preview(statement),
            Own::Connect => connect::preview(statement),
            _ => None,
        }
    }

    pub fn preview_text(self, result: &QueryResult) -> String {
        match self {
            Own::Kafka => kafka::preview_text(result),
            Own::Connect => connect::preview_text(result),
            _ => result.message.clone().unwrap_or_default(),
        }
    }

    pub fn preview_note(self, statement: &str) -> Option<String> {
        match self {
            Own::Kafka => kafka::preview_note(statement),
            Own::Connect => connect::preview_note(statement),
            _ => None,
        }
    }

    /// What a statement inserted from the history ends with.
    pub fn terminator(self) -> &'static str {
        match self {
            Own::Kafka | Own::Connect | Own::Rabbit => "",
            _ => ";",
        }
    }

    /// Whether SQL's completion helps, or misleads.
    pub fn completes_sql(self) -> bool {
        !matches!(self, Own::Kafka | Own::Connect | Own::Rabbit)
    }

    /// What a new console starts with.
    pub fn help(self) -> &'static str {
        match self {
            Own::Kafka => kafka::HELP,
            Own::Connect => connect::HELP,
            Own::Ksql => ksql::HELP,
            Own::Rabbit => rabbit::HELP,
            _ => "",
        }
    }
}

pub fn statements(kind: Kind, text: &str) -> Vec<Range<usize>> {
    if kind.is_search() {
        return search::statements(text);
    }
    if kind.is_mongo() {
        return mongo::statements(text);
    }
    if let Some(own) = own(kind) {
        return own.statements(text);
    }
    if kind.is_redis() {
        redis::statements(text)
    } else if kind.is_observability() {
        observability::statements(text)
    } else {
        sql::statements(text)
    }
}

pub fn statement_at(kind: Kind, caret: usize, text: &str) -> Option<Range<usize>> {
    if kind.is_search() {
        return search::statement_at(caret, text);
    }
    if kind.is_mongo() {
        return mongo::statement_at(caret, text);
    }
    if let Some(own) = own(kind) {
        return own.statement_at(caret, text);
    }
    if kind.is_redis() {
        redis::statement_at(caret, text)
    } else if kind.is_observability() {
        observability::statement_at(caret, text)
    } else {
        sql::statement_at(caret, text)
    }
}

pub fn verb(kind: Kind, statement: &str) -> String {
    if kind.is_search() {
        return search::Request::parse(statement)
            .map_or_else(|_| "the request".into(), |it| it.verb());
    }
    if kind.is_mongo() {
        return mongo::verb(statement);
    }
    if let Some(own) = own(kind) {
        return own.verb(statement);
    }
    if kind.is_redis() {
        redis::verb(statement)
    } else if kind.is_observability() {
        "Query".into()
    } else {
        sql::verb(statement)
    }
}

/// Prometheus, Loki and Tempo only read.
pub fn only_reads(kind: Kind, statement: &str) -> bool {
    if kind.is_search() {
        return search::Request::parse(statement).is_ok_and(|it| it.only_reads());
    }
    if kind.is_mongo() {
        return mongo::only_reads(statement);
    }
    if let Some(own) = own(kind) {
        return own.only_reads(statement);
    }
    if kind.is_redis() {
        redis::only_reads(statement)
    } else {
        kind.is_observability() || sql::only_reads(statement)
    }
}

/// What an agent may run without asking.
pub fn agent_reads(kind: Kind, statement: &str) -> bool {
    if kind.is_search() {
        return search::Request::parse(statement).is_ok_and(|it| it.agent_reads());
    }
    if kind.is_mongo() {
        return mongo::only_reads(statement);
    }
    if let Some(own) = own(kind) {
        return own.agent_reads(statement);
    }
    if kind.is_redis() {
        redis::only_reads(statement)
    } else {
        kind.is_observability() || sql::agent_reads(statement)
    }
}

pub fn danger(kind: Kind, statement: &str) -> Option<String> {
    if kind.is_search() {
        return search::Request::parse(statement).ok()?.danger();
    }
    if kind.is_mongo() {
        return mongo::danger(statement);
    }
    if let Some(own) = own(kind) {
        return own.danger(statement);
    }
    if kind.is_redis() {
        redis::danger(statement)
    } else if kind.is_observability() {
        None
    } else {
        sql::danger(statement)
    }
}

/// What a statement is about, for a tab's name and an export's.
pub fn subject(kind: Kind, statement: &str) -> Option<String> {
    if kind.is_search() {
        return search::subject(statement);
    }
    if let Some(own) = own(kind) {
        return own.subject(statement);
    }
    if kind.is_redis() {
        let words = redis::words(statement).unwrap_or_default();
        let first = words.first().map(|it| it.to_uppercase()).unwrap_or_default();
        let skip = if redis::WITH_SUBCOMMAND.contains(&first.as_str()) { 2 } else { 1 };
        return words.get(skip).cloned();
    }
    if kind.is_mongo() {
        return mongo::subject(statement);
    }
    if kind.is_observability() {
        return observability::subject(statement, kind);
    }
    sql::tables(statement).into_iter().next().map(|it| it.name)
}

/// The name a statement is confirmed by typing; `None` for none.
pub fn typed_name(kind: Kind, statement: &str) -> Option<String> {
    own(kind)?.typed_name(statement)
}

pub fn preview(kind: Kind, statement: &str) -> Option<String> {
    own(kind)?.preview(statement)
}

pub fn preview_text(kind: Kind, result: &QueryResult) -> String {
    match own(kind) {
        Some(own) => own.preview_text(result),
        None => result.message.clone().unwrap_or_default(),
    }
}

pub fn preview_note(kind: Kind, statement: &str) -> Option<String> {
    own(kind)?.preview_note(statement)
}

/// What a statement from the history ends with in a console of this kind.
pub fn terminator(kind: Kind) -> &'static str {
    match own(kind) {
        Some(own) => own.terminator(),
        None if kind.is_redis() || kind.is_mongo() || kind.is_search() => "",
        None => ";",
    }
}

/// Whether SQL's completion is offered.
pub fn completes_sql(kind: Kind) -> bool {
    !kind.is_search() && own(kind).is_none_or(Own::completes_sql)
}

/// What a new console of this kind starts with.
pub fn help(kind: Kind) -> &'static str {
    own(kind).map_or("", Own::help)
}
