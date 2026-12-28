//! A database's or a broker's own client, run in its container by `docker
//! exec -it` in a terminal tab: psql, mysql, redis-cli… (`DockerClient`). The
//! image says which ([`kind_of`]); the env says who to sign in as — by name
//! only: the command says `"$POSTGRES_PASSWORD"` inside `sh -c '…'` and the
//! container's shell expands it, so no secret is on the tab's command line, in
//! its history or in Overterm.

use std::collections::BTreeSet;

use overterm_database::connection::Kind as DatabaseKind;

use super::image_env::ImageEnv;
use crate::commands;
use crate::endpoint::Endpoint;
use crate::models::{ContainerDetail, ContainerSummary};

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

fn split(components: &[String]) -> Vec<String> {
    components
        .iter()
        .flat_map(|it| it.split(['-', '_', '.']).filter(|it| !it.is_empty()).map(str::to_owned))
        .collect()
}

fn has_any(words: &[String], these: &[&str]) -> bool {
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

fn kind_of_readings(readings: &[Vec<String>]) -> Option<ClientKind> {
    readings.iter().find_map(|words| kind_of_words(words))
}

pub fn kind_of_words(words: &[String]) -> Option<ClientKind> {
    IMAGE_WORDS.iter().find(|(_, these)| has_any(words, these)).map(|(kind, _)| *kind)
}

/// The kind a container is, by its image's name. Compose names an image it
/// builds after the project and the service (`shop-wt-fix-redis-timeout-api`),
/// and a worktree's project after its branch: the project's name leading the
/// image's says nothing, so it is dropped. Docker lists an image by its ID
/// once its tag has moved on to a newer one: then `reference` says, the name
/// inspect keeps (`Config.Image`). One Compose built is known by more than its
/// name, its env once `detail` has read it.
pub fn kind_of(
    container: &ContainerSummary,
    reference: Option<&str>,
    detail: Option<&ContainerDetail>,
) -> Option<ClientKind> {
    let components = image_components(container, reference)?;
    kind_of_readings(&readings(&components))
        .or_else(|| built_kind(container, &components, reference, detail))
}

/// Whether Compose built its image, naming it after this service, and the
/// name says no kind: its env, once read, may still.
pub fn is_built_unnamed(container: &ContainerSummary, reference: Option<&str>) -> bool {
    let Some(components) = image_components(container, reference) else { return false };
    kind_of_readings(&readings(&components)).is_none()
        && is_built(container, &components, reference)
}

fn is_built(container: &ContainerSummary, components: &[String], reference: Option<&str>) -> bool {
    let (Some(_), Some(service)) = (container.compose_project(), container.compose_service())
    else {
        return false;
    };
    let service = service.to_lowercase();
    if components.last() != Some(&service) {
        return false;
    }
    // Compose's name for it led with the project's, dropped by now: `db`
    // alone is an image's own name.
    let listed = if container.lists_image_by_id() {
        reference.unwrap_or("")
    } else {
        container.image.as_str()
    };
    self::components(listed).last() != Some(&service)
}

/// A service's image built from a database's: the port that kind serves on,
/// exposed, and either the env its image is told by or sets itself, or a
/// service called a database (`db`). The port alone, or the env alone — an
/// API has its database's password — says nothing.
fn built_kind(
    container: &ContainerSummary,
    components: &[String],
    reference: Option<&str>,
    detail: Option<&ContainerDetail>,
) -> Option<ClientKind> {
    if !is_built(container, components, reference) || readings(components).is_empty() {
        return None;
    }
    let mut ports: BTreeSet<i64> = container
        .ports
        .iter()
        .flatten()
        .filter(|it| it.kind == "tcp")
        .map(|it| it.private_port)
        .collect();
    let exposed = detail.and_then(|it| it.config.exposed_ports.as_ref());
    for port in exposed.into_iter().flat_map(|it| it.keys()) {
        if let Some(number) = port.strip_suffix("/tcp").and_then(swift_int) {
            ports.insert(number);
        }
    }
    let serving: Vec<ClientKind> = ClientKind::ALL
        .into_iter()
        .filter(|kind| kind.database().is_some_and(|(_, port)| ports.contains(&port)))
        .collect();
    let given = detail.map(|it| names(&it.env())).unwrap_or_default();
    let marked = serving
        .iter()
        .find(|kind| ImageEnv::of_client(**kind).marks.iter().any(|it| given.contains(*it)));
    if let Some(kind) = marked {
        return Some(*kind);
    }
    let told = serving.iter().find(|kind| {
        ImageEnv::of_client(**kind)
            .all()
            .iter()
            .any(|it| given.contains(*it) || given.contains(&format!("{it}_FILE")))
    });
    if let Some(kind) = told {
        return Some(*kind);
    }
    if has_any(&split(components), DATABASE_SERVICE_WORDS) {
        serving.first().copied()
    } else {
        None
    }
}

/// Swift's `Int(text)`: an optional sign, then ASCII digits, in range.
fn swift_int(text: &str) -> Option<i64> {
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    if digits.is_empty() || !digits.bytes().all(|it| it.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

/// A container's image's words, by that rule — None when the list names it by
/// its ID and nothing else does.
pub fn image_words(container: &ContainerSummary, reference: Option<&str>) -> Option<Vec<String>> {
    image_components(container, reference).map(|it| split(&it))
}

/// Its image's name's components, a compose project's name dropped.
pub fn image_components(
    container: &ContainerSummary,
    reference: Option<&str>,
) -> Option<Vec<String>> {
    let image = if container.lists_image_by_id() { reference? } else { container.image.as_str() };
    let mut components = components(image);
    if let Some(project) = container.compose_project().map(str::to_lowercase)
        && let Some(last) = components.last_mut()
    {
        let lead = [format!("{project}-"), format!("{project}_")].into_iter().find(|lead| {
            last.starts_with(lead.as_str()) && last.chars().count() > lead.chars().count()
        });
        if let Some(lead) = lead {
            *last = last[lead.len()..].to_owned();
        }
    }
    Some(components)
}

/// The names the env gives a non-empty value. Only the names, never the
/// values, go any further.
pub fn names(env: &[(String, String)]) -> BTreeSet<String> {
    env.iter().filter(|(_, value)| !value.is_empty()).map(|(name, _)| name.clone()).collect()
}

/// The first of `names` the env has, as the container's shell reads it:
/// `"$NAME"`, or `"$(cat "$NAME_FILE")"` for a Docker secret's file (the
/// images' `_FILE` convention). Each name is tried bare, then with `_FILE`,
/// before the next.
pub fn word(names: &[&str], env: &BTreeSet<String>) -> Option<String> {
    for name in names {
        if env.contains(*name) {
            return Some(format!("\"${name}\""));
        }
        if env.contains(&format!("{name}_FILE")) {
            return Some(format!("\"$(cat \"${name}_FILE\")\""));
        }
    }
    None
}

/// Shell statements first, then the client's words: literals, or what
/// [`word`] gives.
pub fn invocation(kind: ClientKind, env: &BTreeSet<String>) -> (Vec<String>, Vec<String>) {
    let names = ImageEnv::of_client(kind);
    let word = |names: &[&str]| word(names, env);
    let owned = |words: &[&str]| words.iter().map(|it| (*it).to_owned()).collect::<Vec<_>>();
    match kind {
        ClientKind::Postgres => {
            // Over the socket, which the official image trusts. Its database
            // is named after POSTGRES_USER unless the env says; Bitnami's is
            // `postgres` whoever the user.
            let user = word(&names.user).unwrap_or_else(|| "postgres".into());
            let database = word(&names.database)
                .or_else(|| word(&["POSTGRES_USER"]))
                .unwrap_or_else(|| "postgres".into());
            let setup = word(&names.password).map(|it| vec![format!("export PGPASSWORD={it}")]);
            (
                setup.unwrap_or_default(),
                vec!["psql".into(), "-U".into(), user, "-d".into(), database],
            )
        }
        ClientKind::Mysql | ClientKind::Mariadb => {
            let mariadb = kind == ClientKind::Mariadb;
            // 11.x images have no `mysql`, 10.3 and older no `mariadb`.
            let mut words = vec![
                if mariadb { "\"$(command -v mariadb || echo mysql)\"" } else { "mysql" }
                    .to_owned(),
            ];
            // The app's own user over root, as Open in Database — when the
            // image made it: it makes one only given its password too.
            if let (Some(user), Some(password)) = (word(&names.user), word(&names.password)) {
                words.extend(["-u".to_owned(), user, format!("-p{password}")]);
            } else {
                words.extend(owned(&["-u", "root"]));
                let empty = env.contains("MYSQL_ALLOW_EMPTY_PASSWORD")
                    || (mariadb && env.contains("MARIADB_ALLOW_EMPTY_ROOT_PASSWORD"));
                if let Some(password) = word(&names.root_password) {
                    words.push(format!("-p{password}"));
                } else if !empty {
                    // Asks for it.
                    words.push("-p".into());
                }
            }
            if let Some(database) = word(&names.database) {
                words.push(database);
            }
            (Vec::new(), words)
        }
        ClientKind::Redis | ClientKind::Valkey => {
            let password = word(&names.password);
            let port = word(&names.port);
            // valkey-cli still reads REDISCLI_AUTH, its old name.
            let mut words = vec![kind.program().to_owned()];
            if let Some(port) = port {
                words.extend(["-p".to_owned(), port]);
            }
            (
                password.map(|it| vec![format!("export REDISCLI_AUTH={it}")]).unwrap_or_default(),
                words,
            )
        }
        ClientKind::Mongo => {
            let user = word(&names.root_user);
            let password = word(&names.root_password);
            // Images before 6 have only `mongo`.
            let mut words = owned(&["\"$(command -v mongosh || echo mongo)\""]);
            if let Some(login) = user.or_else(|| password.as_ref().map(|_| "root".to_owned())) {
                words.extend(["-u".to_owned(), login]);
                if let Some(password) = password {
                    words.extend(["-p".to_owned(), password]);
                }
                words.extend(owned(&["--authenticationDatabase", "admin"]));
            }
            if let Some(database) = word(&names.database) {
                words.push(database);
            }
            (Vec::new(), words)
        }
        ClientKind::Clickhouse => {
            // clickhouse-client reads CLICKHOUSE_USER and _PASSWORD itself:
            // exported only when they come from another name — Bitnami's
            // ADMIN ones, or a secret's file.
            let mut setup = Vec::new();
            for (target, sources) in
                [("CLICKHOUSE_USER", &names.user), ("CLICKHOUSE_PASSWORD", &names.password)]
            {
                if let Some(found) = self::word(sources, env)
                    && found != format!("\"${target}\"")
                {
                    setup.push(format!("export {target}={found}"));
                }
            }
            let mut words = owned(&["clickhouse-client"]);
            if let Some(database) = word(&names.database) {
                words.extend(["--database".to_owned(), database]);
            }
            (setup, words)
        }
        ClientKind::Cassandra => {
            // cqlsh takes no password from the env: it asks.
            let mut words = owned(&["cqlsh"]);
            if let Some(user) = word(&names.user) {
                words.extend(["-u".to_owned(), user]);
            }
            (Vec::new(), words)
        }
        ClientKind::Neo4j => {
            // NEO4J_AUTH is `user/password`, or `none`.
            let Some(auth) = word(&names.auth) else {
                return (Vec::new(), owned(&["cypher-shell"]));
            };
            let split = r#"[ "$NEO4J_AUTH" = none ] || export NEO4J_USERNAME="${NEO4J_AUTH%%/*}" NEO4J_PASSWORD="${NEO4J_AUTH#*/}""#.to_owned();
            let setup = if auth == r#""$NEO4J_AUTH""# {
                vec![split]
            } else {
                vec![format!("NEO4J_AUTH={auth}"), split]
            };
            (setup, owned(&["cypher-shell"]))
        }
        ClientKind::Mssql => {
            // The tools moved to mssql-tools18 in 2022's CU14.
            let mut setup = owned(&[
                "c=/opt/mssql-tools18/bin/sqlcmd",
                r#"[ -x "$c" ] || c=/opt/mssql-tools/bin/sqlcmd"#,
            ]);
            if let Some(password) = word(&names.password) {
                setup.push(format!("export SQLCMDPASSWORD={password}"));
            }
            (setup, owned(&[r#""$c""#, "-S", "localhost", "-U", "sa", "-C"]))
        }
    }
}

/// What runs in the container: the client's own words when nothing in them
/// is for a shell to expand, else `sh -c` and a script.
pub fn arguments(kind: ClientKind, env: &BTreeSet<String>) -> Vec<String> {
    let (setup, words) = invocation(kind, env);
    if setup.is_empty() && !words.iter().any(|it| it.contains(['$', '"', '\''])) {
        return words;
    }
    let mut script = setup;
    script.push(format!("exec {}", words.join(" ")));
    vec!["sh".into(), "-c".into(), script.join("; ")]
}

/// `docker exec -it <name> …`, as typed into a terminal tab.
pub fn command(
    kind: ClientKind,
    container: &ContainerSummary,
    env: &BTreeSet<String>,
    endpoint: Option<&Endpoint>,
) -> String {
    let words = ["docker".to_owned(), "exec".into(), "-it".into(), container.name()]
        .into_iter()
        .chain(arguments(kind, env));
    let quoted: Vec<String> = words.map(|it| commands::quote(&it)).collect();
    format!("{}{}", commands::prefix(endpoint), quoted.join(" "))
}
