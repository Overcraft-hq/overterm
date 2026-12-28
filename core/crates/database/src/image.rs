//! What a database's image is by its name (`DockerClient.Kind`): which client runs
//! inside it, and which kind the Database panel speaks to it as. One table for
//! everyone who meets an image — a container's, a pod's.

use crate::connection::Kind as DatabaseKind;

/// The clients Overterm knows to run inside a container.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ClientKind {
    Postgres,
    Mysql,
    Mariadb,
    Redis,
    Valkey,
    Mongo,
    Clickhouse,
    Cassandra,
    Neo4j,
    Mssql,
}

impl ClientKind {
    pub const ALL: [ClientKind; 10] = [
        ClientKind::Postgres,
        ClientKind::Mysql,
        ClientKind::Mariadb,
        ClientKind::Redis,
        ClientKind::Valkey,
        ClientKind::Mongo,
        ClientKind::Clickhouse,
        ClientKind::Cassandra,
        ClientKind::Neo4j,
        ClientKind::Mssql,
    ];

    /// As Swift's `DockerClient.Kind` names it.
    pub fn raw(self) -> &'static str {
        match self {
            ClientKind::Postgres => "postgres",
            ClientKind::Mysql => "mysql",
            ClientKind::Mariadb => "mariadb",
            ClientKind::Redis => "redis",
            ClientKind::Valkey => "valkey",
            ClientKind::Mongo => "mongo",
            ClientKind::Clickhouse => "clickhouse",
            ClientKind::Cassandra => "cassandra",
            ClientKind::Neo4j => "neo4j",
            ClientKind::Mssql => "mssql",
        }
    }

    pub fn from_raw(raw: &str) -> Option<ClientKind> {
        ClientKind::ALL.into_iter().find(|it| it.raw() == raw)
    }

    /// The client, as its button says it.
    pub fn program(self) -> &'static str {
        match self {
            ClientKind::Postgres => "psql",
            ClientKind::Mysql => "mysql",
            ClientKind::Mariadb => "mariadb",
            ClientKind::Redis => "redis-cli",
            ClientKind::Valkey => "valkey-cli",
            ClientKind::Mongo => "mongosh",
            ClientKind::Clickhouse => "clickhouse-client",
            ClientKind::Cassandra => "cqlsh",
            ClientKind::Neo4j => "cypher-shell",
            ClientKind::Mssql => "sqlcmd",
        }
    }

    /// The Database panel's kind and the port it serves on inside; None for
    /// what the panel doesn't speak.
    pub fn database(self) -> Option<(DatabaseKind, i64)> {
        Some(match self {
            ClientKind::Postgres => (DatabaseKind::Postgres, 5432),
            ClientKind::Mysql => (DatabaseKind::Mysql, 3306),
            ClientKind::Mariadb => (DatabaseKind::Mariadb, 3306),
            ClientKind::Clickhouse => (DatabaseKind::Clickhouse, 8123),
            ClientKind::Redis | ClientKind::Valkey => (DatabaseKind::Redis, 6379),
            // The HTTP API's port: the Database panel doesn't speak Bolt.
            ClientKind::Neo4j => (DatabaseKind::Neo4j, 7474),
            ClientKind::Mongo => (DatabaseKind::Mongodb, 27017),
            ClientKind::Cassandra | ClientKind::Mssql => return None,
        })
    }
}

/// The words of an image's name that mean a kind. The first kind that has one
/// wins: percona-server-mongodb is Mongo, and percona-distribution-postgresql
/// PostgreSQL.
pub const IMAGE_WORDS: [(ClientKind, &[&str]); 10] = [
    (ClientKind::Mongo, &["mongo", "mongodb"]),
    (
        ClientKind::Postgres,
        &["postgres", "postgresql", "postgis", "timescaledb", "pgvector", "citus", "paradedb"],
    ),
    (ClientKind::Mariadb, &["mariadb"]),
    (ClientKind::Mysql, &["mysql", "percona"]),
    (ClientKind::Valkey, &["valkey"]),
    (ClientKind::Redis, &["redis"]),
    (ClientKind::Clickhouse, &["clickhouse"]),
    (ClientKind::Cassandra, &["cassandra", "scylla"]),
    (ClientKind::Neo4j, &["neo4j"]),
    (ClientKind::Mssql, &["mssql"]),
];

/// Words that make an image a tool beside a database rather than the
/// database: an exporter, a UI, a proxy, a keeper.
pub const TOOL_WORDS: &[&str] = &[
    "exporter",
    "express",
    "commander",
    "insight",
    "redisinsight",
    "admin",
    "ui",
    "web",
    "gui",
    "studio",
    "operator",
    "backup",
    "xtrabackup",
    "proxy",
    "router",
    "bouncer",
    "maxscale",
    "keeper",
    "sentinel",
    "manager",
    "meta",
    "client",
    "tools",
    "monitor",
    "agent",
    "connector",
    "migrate",
    "pmm",
];

/// Words a compose service is called by when it is a database, whichever.
pub const DATABASE_SERVICE_WORDS: &[&str] =
    &["db", "database", "databases", "datastore", "pg", "sql", "cache", "kv"];

/// `docker.io/library/postgres:16@sha256:…` → `["library", "postgres"]`:
/// lowercased, the digest dropped, the registry dropped (a first component
/// with a `.` or a `:`, or `localhost`, when more follow), the last
/// component's tag dropped.
pub fn components(image: &str) -> Vec<String> {
    let lowered = image.to_lowercase();
    let name = lowered.split('@').next().unwrap_or("");
    let mut components: Vec<String> =
        name.split('/').filter(|it| !it.is_empty()).map(str::to_owned).collect();
    if components.len() > 1
        && let Some(first) = components.first()
        && (first.contains('.') || first.contains(':') || first == "localhost")
    {
        components.remove(0);
    }
    if let Some(last) = components.last_mut()
        && let Some(colon) = last.rfind(':')
    {
        last.truncate(colon);
    }
    components
}

/// The components' words: each split on `-`, `_` and `.`.
pub fn words(image: &str) -> Vec<String> {
    split(&components(image))
}

pub fn split(components: &[String]) -> Vec<String> {
    components
        .iter()
        .flat_map(|it| it.split(['-', '_', '.']).filter(|it| !it.is_empty()).map(str::to_owned))
        .collect()
}

pub fn has_any(words: &[String], these: &[&str]) -> bool {
    words.iter().any(|word| these.contains(&word.as_str()))
}

/// What an image's name says, in the order to ask it: its last component's
/// own words, then all of them — a registry's path says it too
/// (`mssql/server`) — less a component named for a tool. Only the last
/// component makes the image itself one: `mongo-express` is a UI, and
/// `platform-tools/postgres` PostgreSQL. Empty for a tool.
pub fn readings(components: &[String]) -> Vec<Vec<String>> {
    let is_tool = |component: &String| has_any(&split(std::slice::from_ref(component)), TOOL_WORDS);
    match components.last() {
        Some(last) if !last.is_empty() && !is_tool(last) => {
            let kept: Vec<String> = components.iter().filter(|it| !is_tool(it)).cloned().collect();
            vec![split(std::slice::from_ref(last)), split(&kept)]
        }
        _ => Vec::new(),
    }
}

/// The kind an image is, by the words of its name; None for one named for a
/// tool beside a database (`postgres-exporter`, `mongo-express`).
pub fn kind_of_image(image: &str) -> Option<ClientKind> {
    kind_of_readings(&readings(&components(image)))
}

pub fn kind_of_readings(readings: &[Vec<String>]) -> Option<ClientKind> {
    readings.iter().find_map(|words| kind_of_words(words))
}

pub fn kind_of_words(words: &[String]) -> Option<ClientKind> {
    IMAGE_WORDS.iter().find(|(_, these)| has_any(words, these)).map(|(kind, _)| *kind)
}
