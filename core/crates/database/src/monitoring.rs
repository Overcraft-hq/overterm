//! A server's page (Swift's `DatabaseMonitoring` and what it reads): the
//! headline numbers, sessions, slow queries, who waits on whom, sizes — each
//! part as far as the engine says it, a missing source said with the line
//! that turns it on, never an empty table without a reason.
//!
//! A driver that has a page answers [`Driver::monitoring`](crate::driver::Driver::monitoring)
//! with itself as a [`Monitoring`]; the rest keep its default, `None`, and no
//! page shows. Every read goes through the driver's own connection, and
//! nothing is read unless asked: the page asks only while it shows.

use crate::driver::Answer;
use crate::result::DatabaseError;

/// The page's tabs — a driver says which its engine has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MonitorPart {
    Overview,
    Activity,
    SlowQueries,
    Locks,
    Sizes,
}

impl MonitorPart {
    pub fn title(self) -> &'static str {
        match self {
            MonitorPart::Overview => "Overview",
            MonitorPart::Activity => "Activity",
            MonitorPart::SlowQueries => "Slow Queries",
            MonitorPart::Locks => "Locks",
            MonitorPart::Sizes => "Sizes",
        }
    }
}

/// One headline number: version, uptime, connections of max…
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerFact {
    pub title: String,
    pub value: String,
    pub detail: Option<String>,
}

impl ServerFact {
    pub fn new(title: &str, value: impl Into<String>, detail: Option<String>) -> ServerFact {
        ServerFact { title: title.to_string(), value: value.into(), detail }
    }
}

/// What a measure counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MeasureUnit {
    Count,
    Ratio,
    Seconds,
    PerSecond,
}

/// One of the Overview's numbers as a number (DB-N2): connections, a rate, a
/// hit ratio, a lag — what the page draws over time while it shows.
#[derive(Clone, Debug, PartialEq)]
pub struct ServerMeasure {
    pub name: String,
    pub value: f64,
    pub unit: MeasureUnit,
    /// Its ceiling, drawn as a line: max_connections, maxclients.
    pub limit: Option<f64>,
    /// A counter since the server started: drawn as its rate a second.
    pub cumulative: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ServerOverview {
    pub facts: Vec<ServerFact>,
    /// What the engine wants said beside them (a privilege missing…).
    pub notes: Vec<String>,
    pub measures: Vec<ServerMeasure>,
}

/// Why the engine has nothing to give for a part, and the setting or
/// statement that turns it on, when there is one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MonitorGap {
    pub reason: String,
    pub fix: Option<String>,
}

/// A read that may find its source missing (an extension, a schema, a privilege).
#[derive(Clone, Debug, PartialEq)]
pub enum Monitored<T> {
    Value(T),
    Unavailable(MonitorGap),
}

impl<T> Monitored<T> {
    /// A gap with no fix.
    pub fn gap(reason: &str) -> Monitored<T> {
        Monitored::Unavailable(MonitorGap { reason: reason.to_string(), fix: None })
    }
}

/// A session or connection, as the engine lists it: who, from where, doing what.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Session {
    /// What cancelling it names: a backend's pid, a thread's id.
    pub id: String,
    pub user: Option<String>,
    /// A session may have no database (a document store's, a replication one).
    pub database: Option<String>,
    pub client: Option<String>,
    pub application: Option<String>,
    /// active, idle, idle in transaction, Sleep, Query…
    pub state: Option<String>,
    pub statement: Option<String>,
    /// How long the statement has run — or, idle, how long it has been idle.
    pub seconds: Option<f64>,
    /// What it waits on (a lock, IO, a client).
    pub waiting: Option<String>,
    /// This connection's own session: never cancelled from here.
    pub is_own: bool,
}

impl Session {
    /// Whether it is doing something now, not sitting idle.
    pub fn is_active(&self) -> bool {
        match &self.state {
            Some(state) => !["idle", "sleep", "daemon"].contains(&state.to_lowercase().as_str()),
            None => self.statement.as_deref().is_some_and(|it| !it.is_empty()),
        }
    }
}

/// A statement as the engine's own record of statements sums it up.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SlowQuery {
    pub id: String,
    pub statement: String,
    pub calls: i64,
    /// Seconds, all calls together.
    pub total: f64,
    /// Seconds, a call.
    pub mean: f64,
    pub rows: Option<i64>,
    pub database: Option<String>,
    pub user: Option<String>,
    /// What else the engine's record says of it.
    pub detail: Option<String>,
}

/// A session waiting on another.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LockWait {
    pub waiting: String,
    pub waiting_user: Option<String>,
    pub waiting_statement: Option<String>,
    pub blocking: String,
    pub blocking_user: Option<String>,
    pub blocking_statement: Option<String>,
    /// The lock: its mode and what it is on.
    pub lock: Option<String>,
    pub seconds: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SizeEntry {
    /// A database, a table, an index (its table in `detail`).
    pub name: String,
    pub schema: Option<String>,
    pub bytes: i64,
    /// What else the engine says: rows (estimated), the index's table.
    pub detail: Option<String>,
    /// What `bytes` counts when it isn't bytes — "nodes", "messages".
    pub unit: Option<String>,
}

impl SizeEntry {
    /// As the page and the agents say it.
    pub fn size(&self) -> String {
        match &self.unit {
            Some(unit) => format!("{} {unit}", self.bytes),
            None => crate::byte_count::binary(self.bytes),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sizes {
    pub databases: Vec<SizeEntry>,
    pub tables: Vec<SizeEntry>,
    pub indexes: Vec<SizeEntry>,
    /// What couldn't be read, and why.
    pub notes: Vec<String>,
}

/// One way a session is stopped, as the menu and the confirmation say it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionStop {
    /// What [`Monitoring::stop_session`] is called with.
    pub terminate: bool,
    /// The menu item: "Terminate Transaction…".
    pub menu: String,
    /// The confirmation's question.
    pub title: String,
    /// What is sent, as the confirmation shows it.
    pub command: String,
    /// What it does.
    pub effect: String,
    pub button: String,
}

/// A driver whose engine says what it is doing. Each read is its own call,
/// so a page asks only for the tab it shows; what the engine can't say has
/// its default, said.
///
/// A trait beside [`Driver`](crate::driver::Driver) rather than more of its
/// methods: most engines have no page, and those that do fill it in parts.
/// The page reaches it through `Driver::monitoring`, so a boxed driver —
/// what the factory makes — answers without the shell knowing its type, and
/// `parts` is the driver's own: one driver may serve kinds with different
/// pages (PostgreSQL and Redshift).
pub trait Monitoring: Send + Sync {
    /// The page's tabs; empty, no page.
    fn parts(&self) -> Vec<MonitorPart>;

    fn overview(&self) -> Answer<'_, ServerOverview>;

    fn activity(&self) -> Answer<'_, Monitored<Vec<Session>>> {
        Box::pin(async { Ok(Monitored::gap("This engine doesn't list its sessions.")) })
    }

    fn slow_queries(&self) -> Answer<'_, Monitored<Vec<SlowQuery>>> {
        Box::pin(async { Ok(Monitored::gap("This engine keeps no record of slow queries.")) })
    }

    fn locks(&self) -> Answer<'_, Monitored<Vec<LockWait>>> {
        Box::pin(async { Ok(Monitored::gap("This engine doesn't say who waits on whom.")) })
    }

    fn sizes(&self) -> Answer<'_, Monitored<Sizes>> {
        Box::pin(async { Ok(Monitored::gap("This engine doesn't say its sizes.")) })
    }

    /// Stops a session's statement — or, `terminate`, ends the session.
    /// Refused on a read-only connection and on the connection's own session.
    fn stop_session<'a>(&'a self, _session: &'a str, _terminate: bool) -> Answer<'a, ()> {
        Box::pin(async { Err(DatabaseError::failed("Sessions can't be cancelled here.")) })
    }

    /// The engine's own consistency check, run on request; `None` where it has none.
    fn integrity_check(&self) -> Answer<'_, Option<String>> {
        Box::pin(async { Ok(None) })
    }

    /// How a session is stopped on this engine; `None`: the SQL engines' two.
    fn session_stops(&self, _session: &Session) -> Option<Vec<SessionStop>> {
        None
    }
}

/// A ratio as the page says it: `42.5%`.
pub fn percent(ratio: f64) -> String {
    format!("{:.1}%", ratio * 100.0)
}

/// `printf`'s `%.3g` of a number past what the page says in full: three
/// significant digits, the exponent's sign and at least two of its digits.
pub fn three_digits(value: f64) -> String {
    if !value.is_finite() {
        return if value.is_nan() {
            "nan".into()
        } else if value > 0.0 {
            "inf".into()
        } else {
            "-inf".into()
        };
    }
    if value == 0.0 {
        return if value.is_sign_negative() { "-0".into() } else { "0".into() };
    }
    let written = format!("{value:.2e}");
    let (mantissa, exponent) = written.split_once('e').unwrap_or((&written, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    if (-4..3).contains(&exponent) {
        // In range, %g writes it plainly, with the digits its precision leaves.
        let decimals = usize::try_from(2 - exponent).unwrap_or(0);
        let plain = format!("{value:.decimals$}");
        return if plain.contains('.') {
            plain.trim_end_matches('0').trim_end_matches('.').to_string()
        } else {
            plain
        };
    }
    let mantissa = if mantissa.contains('.') {
        mantissa.trim_end_matches('0').trim_end_matches('.')
    } else {
        mantissa
    };
    let sign = if exponent < 0 { '-' } else { '+' };
    format!("{mantissa}e{sign}{:02}", exponent.unsigned_abs())
}

/// A time as the page says it (Swift's `OpsText.duration`): 0.004 → `4 ms`,
/// 75 → `1 min 15 s`, 90061 → `1 d 1 h`; a reading no integer holds — a
/// counter gone wrong — said, never trapped on.
pub fn duration(seconds: f64) -> String {
    if !seconds.is_finite() {
        return "—".into();
    }
    if seconds.abs() >= 1e12 {
        return format!("{} s", three_digits(seconds));
    }
    if seconds < 1.0 {
        return format!("{} ms", (seconds * 1000.0).round() as i64);
    }
    if seconds < 60.0 {
        return format!("{seconds:.1} s");
    }
    let whole = seconds as i64;
    if whole < 3600 {
        return format!("{} min {} s", whole / 60, whole % 60);
    }
    if whole < 86400 {
        return format!("{} h {} min", whole / 3600, whole % 3600 / 60);
    }
    format!("{} d {} h", whole / 86400, whole % 86400 / 3600)
}

impl MeasureUnit {
    /// A value as the chart's headline says it (Swift's `ServerMeasure.format`).
    pub fn format(self, value: f64) -> String {
        if !value.is_finite() {
            return "—".into();
        }
        // Past what an integer holds exactly, a whole number in exponent form.
        let whole = |value: f64| {
            if value.abs() < 1e15 {
                (value.round() as i64).to_string()
            } else {
                three_digits(value)
            }
        };
        match self {
            MeasureUnit::Count if value.round() == value => whole(value),
            MeasureUnit::Count => format!("{value:.1}"),
            MeasureUnit::Ratio => percent(value),
            MeasureUnit::Seconds => duration(value),
            MeasureUnit::PerSecond if value >= 100.0 => format!("{}/s", whole(value)),
            MeasureUnit::PerSecond => format!("{value:.1}/s"),
        }
    }
}

/// Foundation's `.whitespaces`: the space separators and the tab.
fn is_space(c: char) -> bool {
    matches!(
        c,
        '\t' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}' | '\u{202f}' | '\u{205f}' | '\u{3000}'
    )
}

/// Swift's `Character.isNewline`, a scalar at a time.
fn is_newline(c: char) -> bool {
    matches!(c, '\n' | '\u{b}' | '\u{c}' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

/// A statement on one line, cut at `limit` characters, its password
/// literals masked: what a row, the clipboard and an agent's table get
/// (Swift's `OpsText.statement`).
pub fn statement(text: Option<&str>, limit: usize) -> String {
    use unicode_segmentation::UnicodeSegmentation;
    let Some(text) = text else { return String::new() };
    let masked = mask_secrets(text);
    let line = masked
        .split(is_newline)
        .filter(|it| !it.is_empty())
        .map(|it| it.trim_matches(is_space))
        .collect::<Vec<_>>()
        .join(" ");
    if line.graphemes(true).count() > limit {
        let cut: String = line.graphemes(true).take(limit).collect();
        return format!("{cut}…");
    }
    line
}

fn pattern(text: &str) -> regex::Regex {
    regex::Regex::new(text).expect("a pattern of the crate's own")
}

struct Masks {
    sql: regex::Regex,
    oracle: regex::Regex,
    auth: regex::Regex,
    auth2: regex::Regex,
    hello: regex::Regex,
    hello_auth: regex::Regex,
    migrate: regex::Regex,
    migrate_auth: regex::Regex,
    config: regex::Regex,
    acl: regex::Regex,
    acl_password: regex::Regex,
    document: regex::Regex,
    db_auth: regex::Regex,
}

fn masks() -> &'static Masks {
    static MASKS: std::sync::OnceLock<Masks> = std::sync::OnceLock::new();
    MASKS.get_or_init(|| Masks {
        sql: pattern(
            r"(?i)\b(PASSWORD|IDENTIFIED\s+BY|IDENTIFIED\s+WITH\s+\S+\s+(?:BY|AS)|USING)(\s*\(?\s*)(?:E|N)?'(?:[^'\\]|''|\\.)*'",
        ),
        oracle: pattern(r#"(?i)\b(IDENTIFIED\s+BY\s+)(?:"[^"]*"|[^\s'";]+)"#),
        auth: pattern(r"(?i)^(\s*AUTH\s+(?:\S+\s+)?)\S+\s*$"),
        auth2: pattern(r"(?i)(\bAUTH2\s+\S+\s+)\S+"),
        hello: pattern(r"(?i)^\s*HELLO\b"),
        hello_auth: pattern(r"(?i)(\bAUTH\s+\S+\s+)\S+"),
        migrate: pattern(r"(?i)^\s*MIGRATE\b"),
        migrate_auth: pattern(r"(?i)(\bAUTH\s+)\S+"),
        config: pattern(r"(?i)(\bCONFIG\s+SET\s+(?:requirepass|masterauth|masteruser)\s+)\S+"),
        acl: pattern(r"(?i)^\s*ACL\s+SETUSER\b"),
        acl_password: pattern(r"(\s)([<>#])\S+"),
        document: pattern(
            r#"(?i)\b((?:pwd|password|newPassword)\s*["']?\s*:\s*)(?:"(?:[^"\\]|\\.)*"|'(?:[^'\\]|\\.)*'|`[^`]*`)"#,
        ),
        db_auth: pattern(
            r#"(?i)(\bdb\s*\.\s*auth\s*\(\s*(?:"[^"]*"|'[^']*')\s*,\s*)(?:"(?:[^"\\]|\\.)*"|'(?:[^'\\]|\\.)*')"#,
        ),
    })
}

/// Another session's statement may set a password — `PASSWORD '…'`,
/// `IDENTIFIED BY '…'`, `IDENTIFIED WITH plugin AS '…'`, `USING '…'`,
/// MariaDB's `PASSWORD('…')`, Oracle's bare or quoted word —, and Redis's and
/// MongoDB's a line at a time (`AUTH`, `HELLO … AUTH`, `MIGRATE … AUTH`,
/// `CONFIG SET requirepass`, `ACL SETUSER`'s `>pass`, a document's `pwd:`,
/// `db.auth(user, pass)`): the literal is masked wherever a statement is
/// shown or told to an agent (Swift's `OpsText.maskSecrets`).
pub fn mask_secrets(text: &str) -> String {
    let masks = masks();
    let text = masks.sql.replace_all(text, "$1$2'••••'");
    let text = masks.oracle.replace_all(&text, "$1\"••••\"");
    let lines: Vec<String> = text
        .split('\n')
        .map(|line| {
            let line = masks.auth.replace_all(line, "$1••••");
            let mut line = masks.auth2.replace_all(&line, "$1••••").into_owned();
            if masks.hello.is_match(&line) {
                line = masks.hello_auth.replace_all(&line, "$1••••").into_owned();
            } else if masks.migrate.is_match(&line) {
                line = masks.migrate_auth.replace_all(&line, "$1••••").into_owned();
            }
            line = masks.config.replace_all(&line, "$1••••").into_owned();
            if masks.acl.is_match(&line) {
                line = masks.acl_password.replace_all(&line, "$1$2••••").into_owned();
            }
            line
        })
        .collect();
    let text = lines.join("\n");
    let text = masks.document.replace_all(&text, "$1\"••••\"");
    masks.db_auth.replace_all(&text, "$1\"••••\"").into_owned()
}

impl SessionStop {
    /// Who a session is and what it runs, as a confirmation says it.
    pub fn said(session: &Session) -> String {
        let who: Vec<&str> = [&session.user, &session.database, &session.client]
            .into_iter()
            .filter_map(|it| it.as_deref())
            .collect();
        format!("{}\n{}", who.join(" · "), statement(session.statement.as_deref(), 400))
    }

    /// The SQL engines' two: cancel the statement, terminate the session —
    /// MySQL's and MariaDB's `KILL`, else PostgreSQL's functions.
    pub fn sql(session: &Session, mysql: bool) -> Vec<SessionStop> {
        let id = &session.id;
        vec![
            SessionStop {
                terminate: false,
                menu: "Cancel Statement…".into(),
                title: format!("Cancel session {id}'s statement?"),
                command: if mysql {
                    format!("KILL QUERY {id}")
                } else {
                    format!("pg_cancel_backend({id})")
                },
                effect: format!(
                    "{}\n\nThe statement stops; the session stays.",
                    Self::said(session)
                ),
                button: "Cancel Statement".into(),
            },
            SessionStop {
                terminate: true,
                menu: "Terminate Session…".into(),
                title: format!("End session {id}?"),
                command: if mysql {
                    format!("KILL {id}")
                } else {
                    format!("pg_terminate_backend({id})")
                },
                effect: format!(
                    "{}\n\nIts connection is closed; what it hadn't committed is rolled back.",
                    Self::said(session)
                ),
                button: "Terminate".into(),
            },
        ]
    }
}

/// A row of a catalog query, read by column name, case ignored — the
/// engines' answers are text (Swift's `ResultRow`).
#[derive(Clone, Debug)]
pub struct ResultRow<'a> {
    columns: std::sync::Arc<std::collections::HashMap<String, usize>>,
    values: &'a [Option<String>],
}

impl<'a> ResultRow<'a> {
    /// Each row of a result; a name twice is its first column.
    pub fn rows(result: &'a crate::result::QueryResult) -> Vec<ResultRow<'a>> {
        let mut index = std::collections::HashMap::new();
        for (at, name) in result.columns.iter().enumerate() {
            index.entry(name.to_lowercase()).or_insert(at);
        }
        let columns = std::sync::Arc::new(index);
        result.rows.iter().map(|values| ResultRow { columns: columns.clone(), values }).collect()
    }

    pub fn get(&self, name: &str) -> Option<&'a str> {
        let at = *self.columns.get(&name.to_lowercase())?;
        self.values.get(at)?.as_deref()
    }

    /// A whole number, or a decimal's whole part.
    pub fn int(&self, name: &str) -> Option<i64> {
        let text = self.get(name)?;
        text.parse::<i64>()
            .ok()
            .or_else(|| text.parse::<f64>().ok().filter(|it| it.is_finite()).map(|it| it as i64))
    }

    pub fn double(&self, name: &str) -> Option<f64> {
        self.get(name)?.parse::<f64>().ok()
    }

    /// t/f, 1/0, YES/NO, true/false, on.
    pub fn bool(&self, name: &str) -> bool {
        let value = self.get(name).unwrap_or_default().to_lowercase();
        ["t", "1", "true", "yes", "y", "on"].contains(&value.as_str())
    }
}

/// Size rows as the SQL engines' size queries give them — `name`, `schema`,
/// `bytes`, `detail` (Swift's `PostgresOps.sizes`); a row without a name left
/// out. ClickHouse's are `size`: there `bytes` is a column of `system.parts`
/// that an alias would shadow.
pub fn sizes_of(result: &crate::result::QueryResult) -> Vec<SizeEntry> {
    ResultRow::rows(result)
        .into_iter()
        .filter_map(|row| {
            Some(SizeEntry {
                name: row.get("name")?.to_string(),
                schema: row.get("schema").map(str::to_string),
                bytes: row.int("bytes").or_else(|| row.int("size")).unwrap_or(0),
                detail: row.get("detail").map(str::to_string),
                unit: None,
            })
        })
        .collect()
}

/// The SQL engines' statement records as rows — `id`, `database`, `user`,
/// `calls`, `total`, `mean`, `rows`, `query` — by total time (Swift's
/// `PostgresOps.slowQueries`, MySQL's too); an id made unique by its
/// database, user and place, as one query id may be several users'.
pub fn slow_queries_of(result: &crate::result::QueryResult) -> Vec<SlowQuery> {
    let mut out: Vec<SlowQuery> = ResultRow::rows(result)
        .iter()
        .enumerate()
        .map(|(index, row)| SlowQuery {
            id: format!(
                "{}\u{1}{}\u{1}{}\u{1}{index}",
                row.get("id").unwrap_or_default(),
                row.get("database").unwrap_or_default(),
                row.get("user").unwrap_or_default()
            ),
            statement: row.get("query").unwrap_or_default().to_string(),
            calls: row.int("calls").unwrap_or(0),
            total: row.double("total").unwrap_or(0.0),
            mean: row.double("mean").unwrap_or(0.0),
            rows: row.int("rows"),
            database: row.get("database").map(str::to_string),
            user: row.get("user").map(str::to_string),
            detail: None,
        })
        .collect();
    out.sort_by(|a, b| b.total.total_cmp(&a.total));
    out
}

/// Lock waits as rows — `waiting`, `waiting_user`, `waiting_query`,
/// `blocking`… (Swift's `PostgresOps.locks`, MySQL's too).
pub fn locks_of(result: &crate::result::QueryResult) -> Vec<LockWait> {
    ResultRow::rows(result)
        .iter()
        .map(|row| {
            let text = |name: &str| row.get(name).map(str::to_string);
            LockWait {
                waiting: row.get("waiting").unwrap_or_default().to_string(),
                waiting_user: text("waiting_user"),
                waiting_statement: text("waiting_query"),
                blocking: row.get("blocking").unwrap_or_default().to_string(),
                blocking_user: text("blocking_user"),
                blocking_statement: text("blocking_query"),
                lock: text("lock"),
                seconds: row.double("seconds"),
            }
        })
        .collect()
}

/// The page's shapes as JSON, as the shared answers record them
/// (`Tests/Answers/database/monitoring-*`, Swift's `MonitoringJSON`): a
/// double as text with six decimals, since JSON's numbers come back as
/// integers or not depending on the side that wrote them.
pub mod shape {
    use serde_json::{Value, json};

    use super::*;

    pub fn number(value: f64) -> Value {
        if value.is_finite() {
            json!(format!("{value:.6}"))
        } else if value.is_nan() {
            json!("nan")
        } else if value > 0.0 {
            json!("inf")
        } else {
            json!("-inf")
        }
    }

    fn maybe(value: Option<f64>) -> Value {
        value.map_or(Value::Null, number)
    }

    pub fn unit(unit: MeasureUnit) -> &'static str {
        match unit {
            MeasureUnit::Count => "count",
            MeasureUnit::Ratio => "ratio",
            MeasureUnit::Seconds => "seconds",
            MeasureUnit::PerSecond => "per-second",
        }
    }

    pub fn overview(overview: &ServerOverview) -> Value {
        json!({
            "facts": overview.facts.iter().map(|it| json!({"title": it.title, "value": it.value, "detail": it.detail})).collect::<Vec<_>>(),
            "notes": overview.notes,
            "measures": overview.measures.iter().map(|it| json!({
                "name": it.name, "value": number(it.value), "unit": unit(it.unit), "limit": maybe(it.limit), "cumulative": it.cumulative,
            })).collect::<Vec<_>>(),
        })
    }

    pub fn session(session: &Session) -> Value {
        json!({
            "id": session.id, "user": session.user, "database": session.database, "client": session.client,
            "application": session.application, "state": session.state, "statement": session.statement,
            "seconds": maybe(session.seconds), "waiting": session.waiting, "own": session.is_own,
        })
    }

    /// A session from its shape (the answers' inputs).
    pub fn session_from(value: &Value) -> Session {
        let text = |name: &str| value.get(name).and_then(Value::as_str).map(str::to_string);
        Session {
            id: text("id").unwrap_or_default(),
            user: text("user"),
            database: text("database"),
            client: text("client"),
            application: text("application"),
            state: text("state"),
            statement: text("statement"),
            seconds: text("seconds").and_then(|it| it.parse().ok()),
            waiting: text("waiting"),
            is_own: value.get("own").and_then(Value::as_bool).unwrap_or(false),
        }
    }

    /// A result from its shape: `{"columns": [...], "rows": [[text or null]]}`.
    pub fn result_from(value: &Value) -> crate::result::QueryResult {
        let columns: Vec<String> = value["columns"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|it| it.as_str().map(str::to_string))
            .collect();
        let rows = value["rows"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|row| {
                row.as_array()
                    .into_iter()
                    .flatten()
                    .map(|cell| cell.as_str().map(str::to_string))
                    .collect()
            })
            .collect();
        crate::result::QueryResult { columns, rows, ..Default::default() }
    }

    pub fn slow(query: &SlowQuery) -> Value {
        json!({
            "id": query.id, "statement": query.statement, "calls": query.calls, "total": number(query.total),
            "mean": number(query.mean), "rows": query.rows, "database": query.database, "user": query.user, "detail": query.detail,
        })
    }

    pub fn lock(lock: &LockWait) -> Value {
        json!({
            "waiting": lock.waiting, "waiting-user": lock.waiting_user, "waiting-statement": lock.waiting_statement,
            "blocking": lock.blocking, "blocking-user": lock.blocking_user, "blocking-statement": lock.blocking_statement,
            "lock": lock.lock, "seconds": maybe(lock.seconds),
        })
    }

    pub fn entry(entry: &SizeEntry) -> Value {
        json!({
            "name": entry.name, "schema": entry.schema, "bytes": entry.bytes, "detail": entry.detail,
            "unit": entry.unit, "size": entry.size(),
        })
    }

    pub fn sizes(sizes: &Sizes) -> Value {
        json!({
            "databases": sizes.databases.iter().map(entry).collect::<Vec<_>>(),
            "tables": sizes.tables.iter().map(entry).collect::<Vec<_>>(),
            "indexes": sizes.indexes.iter().map(entry).collect::<Vec<_>>(),
            "notes": sizes.notes,
        })
    }

    pub fn gap(gap: &MonitorGap) -> Value {
        json!({"reason": gap.reason, "fix": gap.fix})
    }

    pub fn monitored<T>(value: &Monitored<T>, encode: impl Fn(&T) -> Value) -> Value {
        match value {
            Monitored::Value(value) => json!({"value": encode(value)}),
            Monitored::Unavailable(it) => json!({"unavailable": gap(it)}),
        }
    }

    pub fn stop(stop: &SessionStop) -> Value {
        json!({
            "terminate": stop.terminate, "menu": stop.menu, "title": stop.title,
            "command": stop.command, "effect": stop.effect, "button": stop.button,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Nothing;

    impl Monitoring for Nothing {
        fn parts(&self) -> Vec<MonitorPart> {
            vec![MonitorPart::Overview]
        }

        fn overview(&self) -> Answer<'_, ServerOverview> {
            Box::pin(async { Ok(ServerOverview::default()) })
        }
    }

    #[test]
    fn what_an_engine_cant_say_is_said() {
        let page = Nothing;
        let Monitored::Unavailable(gap) = futures_lite(page.activity()).unwrap() else {
            panic!("no sessions here")
        };
        assert_eq!(gap.reason, "This engine doesn't list its sessions.");
        assert_eq!(
            futures_lite(page.stop_session("1", true)).unwrap_err().to_string(),
            "Sessions can't be cancelled here."
        );
        assert_eq!(futures_lite(page.integrity_check()).unwrap(), None);
        assert_eq!(MonitorPart::SlowQueries.title(), "Slow Queries");
        assert_eq!(percent(0.425), "42.5%");
        let active = Session { state: Some("Sleep".into()), ..Session::default() };
        assert!(!active.is_active());
        assert!(Session { statement: Some("SELECT 1".into()), ..Session::default() }.is_active());
        let entry = SizeEntry { bytes: 1_500_000, ..SizeEntry::default() };
        assert_eq!(entry.size(), "1.4 MB");
        assert_eq!(SizeEntry { unit: Some("nodes".into()), ..entry }.size(), "1500000 nodes");
    }

    /// The defaults answer at once: polled once, with no waker needed.
    fn futures_lite<T>(mut answer: Answer<'_, T>) -> Result<T, DatabaseError> {
        use std::task::{Context, Poll, Waker};
        match answer.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
            Poll::Ready(value) => value,
            Poll::Pending => panic!("a default waited"),
        }
    }
}
