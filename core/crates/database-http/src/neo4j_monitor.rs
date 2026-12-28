//! Neo4j's Server page (Swift's `Neo4jOps` and `Neo4jTransaction`):
//! `SHOW TRANSACTIONS` as sessions, as the statements running now (Neo4j's
//! record of finished ones is a file on the server) and as lock waits,
//! the store's size from JMX. Pure: the driver asks, these read.

use std::collections::HashMap;

use overterm_database::monitoring::{LockWait, Session, SessionStop, SlowQuery, statement};
use serde_json::{Map, Value};

/// The statement the page lists transactions with: its own is told by it.
pub const SHOW_TRANSACTIONS: &str = "SHOW TRANSACTIONS YIELD *";

fn strings(value: Option<&Value>) -> Vec<&str> {
    value.and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect()
}

/// Either API's rows as records by column name, raw values; a name twice
/// keeps its first.
pub fn records(data: &[u8]) -> Vec<Map<String, Value>> {
    let Ok(Value::Object(object)) = serde_json::from_slice::<Value>(data) else {
        return Vec::new();
    };
    let record = |names: &[&str], values: &[Value]| {
        let mut out = Map::new();
        for (name, value) in names.iter().zip(values) {
            if !out.contains_key(*name) {
                out.insert((*name).to_string(), value.clone());
            }
        }
        out
    };
    if let Some(query) = object.get("data").and_then(Value::as_object) {
        let fields = strings(query.get("fields"));
        return query
            .get("values")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_array)
            .map(|values| record(&fields, values))
            .collect();
    }
    let Some(result) = object
        .get("results")
        .and_then(Value::as_array)
        .and_then(|it| it.first())
        .and_then(Value::as_object)
    else {
        return Vec::new();
    };
    let columns = strings(result.get("columns"));
    result
        .get("data")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_object)
        .map(|entry| {
            let row =
                entry.get("row").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
            record(&columns, row)
        })
        .collect()
}

/// A transaction as `SHOW TRANSACTIONS` lists it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Transaction {
    pub id: String,
    pub database: Option<String>,
    pub user: Option<String>,
    pub client: Option<String>,
    pub query: Option<String>,
    pub status: Option<String>,
    pub seconds: Option<f64>,
    pub application: Option<String>,
    pub is_own: bool,
}

impl Transaction {
    /// `Blocked by: [neo4j-transaction-3, …]`'s ids.
    pub fn blocked_by(&self) -> Vec<String> {
        let Some(status) = self.status.as_deref().filter(|it| it.starts_with("Blocked by")) else {
            return Vec::new();
        };
        let (Some(open), Some(close)) = (status.find('['), status.rfind(']')) else {
            return Vec::new();
        };
        if open >= close {
            return Vec::new();
        }
        status[open + 1..close]
            .split(',')
            .map(|it| it.trim_matches(|c| c == ' ' || c == '\t').to_string())
            .filter(|it| !it.is_empty())
            .collect()
    }

    pub fn session(&self) -> Session {
        let blockers = self.blocked_by();
        Session {
            id: self.id.clone(),
            user: self.user.clone(),
            database: self.database.clone(),
            client: self.client.clone(),
            application: self.application.clone(),
            state: Some(if blockers.is_empty() {
                self.status.clone().unwrap_or_else(|| "Running".into())
            } else {
                "Blocked".into()
            }),
            statement: self.query.clone(),
            seconds: self.seconds,
            waiting: (!blockers.is_empty()).then(|| blockers.join(", ")),
            is_own: self.is_own,
        }
    }
}

fn text(row: &Map<String, Value>, name: &str) -> Option<String> {
    row.get(name).and_then(Value::as_str).map(str::to_string)
}

/// `SHOW TRANSACTIONS YIELD *`'s rows; the one that ran it (by this user,
/// its own statement) is the page's own.
pub fn transactions(rows: &[Map<String, Value>], user: &str) -> Vec<Transaction> {
    rows.iter()
        .filter_map(|row| {
            let id = text(row, "transactionId")?;
            let query = text(row, "currentQuery").filter(|it| !it.is_empty());
            let username = text(row, "username");
            let seconds = row.get("elapsedTime").and_then(duration).or_else(|| {
                row.get("elapsedTimeMillis").and_then(Value::as_f64).map(|it| it / 1000.0)
            });
            let application = row
                .get("metaData")
                .and_then(Value::as_object)
                .and_then(|it| text(it, "app"))
                .or_else(|| text(row, "protocol"));
            let is_own = username.as_deref().unwrap_or_default() == user
                && query.as_deref().map(str::trim) == Some(SHOW_TRANSACTIONS);
            Some(Transaction {
                id,
                database: text(row, "database"),
                user: username,
                client: text(row, "clientAddress"),
                query,
                status: text(row, "status"),
                seconds,
                application,
                is_own,
            })
        })
        .collect()
}

/// A Duration as the HTTP API writes it — `PT1M3.5S`, `P1DT2H` — or seconds
/// as a number.
pub fn duration(value: &Value) -> Option<f64> {
    if let Some(number) = value.as_f64() {
        return Some(number);
    }
    if let Some(flag) = value.as_bool() {
        return Some(if flag { 1.0 } else { 0.0 });
    }
    let text = value.as_str()?.strip_prefix('P')?;
    let mut total = 0.0;
    let mut number = String::new();
    let mut in_time = false;
    for c in text.chars() {
        if c == 'T' {
            in_time = true;
        } else if c.is_numeric() || c == '.' || c == '-' {
            number.push(c);
        } else {
            let n: f64 = number.parse().unwrap_or(0.0);
            number.clear();
            total += match (c, in_time) {
                ('Y', false) => n * 365.0 * 86400.0,
                ('M', false) => n * 30.0 * 86400.0,
                ('W', false) => n * 7.0 * 86400.0,
                ('D', false) => n * 86400.0,
                ('H', true) => n * 3600.0,
                ('M', true) => n * 60.0,
                ('S', true) => n,
                _ => return None,
            };
        }
    }
    Some(total)
}

/// Who waits on whom, from each transaction's `Blocked by:`.
pub fn waits(transactions: &[Transaction]) -> Vec<LockWait> {
    let mut by_id: HashMap<&str, &Transaction> = HashMap::new();
    for transaction in transactions {
        by_id.entry(transaction.id.as_str()).or_insert(transaction);
    }
    transactions
        .iter()
        .flat_map(|waiting| {
            let by_id = &by_id;
            waiting.blocked_by().into_iter().map(move |blocking| {
                let blocker = by_id.get(blocking.as_str());
                LockWait {
                    waiting: waiting.id.clone(),
                    waiting_user: waiting.user.clone(),
                    waiting_statement: waiting.query.clone(),
                    blocking_user: blocker.and_then(|it| it.user.clone()),
                    blocking_statement: blocker.and_then(|it| it.query.clone()),
                    blocking,
                    lock: waiting.database.as_ref().map(|it| format!("a lock in {it}")),
                    seconds: waiting.seconds,
                }
            })
        })
        .collect()
}

/// The statements running now, as Slow Queries shows them: Neo4j keeps its
/// record of finished ones in a file on the server.
pub fn running(transactions: &[Transaction]) -> Vec<SlowQuery> {
    transactions
        .iter()
        .filter(|it| !it.is_own && it.query.as_deref().is_some_and(|it| !it.is_empty()))
        .map(|it| SlowQuery {
            id: it.id.clone(),
            statement: it.query.clone().unwrap_or_default(),
            calls: 1,
            total: it.seconds.unwrap_or(0.0),
            mean: it.seconds.unwrap_or(0.0),
            rows: None,
            database: it.database.clone(),
            user: it.user.clone(),
            detail: None,
        })
        .collect()
}

/// JMX's "Store sizes" (4.x: TotalStoreSize) or the store's size metric (5.x).
pub fn store_size(rows: &[Map<String, Value>], database: &str) -> Option<i64> {
    let number = |value: Option<&Value>| {
        let value = value?;
        value.as_i64().or_else(|| value.as_f64().map(|it| it as i64))
    };
    for row in rows {
        let name = row.get("name").and_then(Value::as_str).unwrap_or_default();
        let Some(attributes) = row.get("attributes").and_then(Value::as_object) else { continue };
        if name.contains("Store sizes")
            && (name.contains(database) || !name.contains("database="))
            && let Some(total) =
                number(attributes.get("TotalStoreSize").and_then(|it| it.get("value")))
        {
            return Some(total);
        }
        if name.to_lowercase().contains(&format!("{database}.store.size.total"))
            && let Some(value) = number(attributes.get("Value").and_then(|it| it.get("value")))
        {
            return Some(value);
        }
    }
    None
}

/// A Cypher string literal: `'it\'s'`.
pub fn string(text: &str) -> String {
    format!("'{}'", text.replace('\\', "\\\\").replace('\'', "\\'"))
}

/// TERMINATE TRANSACTION: what it changed is rolled back.
pub fn session_stops(session: &Session) -> Vec<SessionStop> {
    let who: Vec<&str> = [&session.user, &session.database, &session.client]
        .into_iter()
        .filter_map(|it| it.as_deref())
        .collect();
    vec![SessionStop {
        terminate: true,
        menu: "Terminate Transaction…".into(),
        title: format!("Terminate {}?", session.id),
        command: format!("TERMINATE TRANSACTION {}", string(&session.id)),
        effect: format!(
            "{}\n{}\n\nIts statement stops and what it changed is rolled back.",
            who.join(" · "),
            statement(session.statement.as_deref(), 400)
        ),
        button: "Terminate".into(),
    }]
}
