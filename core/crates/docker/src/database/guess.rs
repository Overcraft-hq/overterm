//! A database container, as a connection for the Database panel
//! (`DockerDatabaseGuess`): its kind from the image, its user, password and
//! database from the variables the image's own documentation asks for, its
//! port as published on this computer.
//!
//! A port that isn't published can't be reached from here (Docker Desktop's
//! containers live in a VM): no guess then, but why not ([`Refusal`]), and
//! what to do about it. A remote engine's is reached at its host — through ssh
//! to it, for `ssh://`, as the engine is: the Database client's own tunnel,
//! which reaches a port bound to the host's loopback too.

use std::collections::BTreeSet;

use overterm_database::checkouts;
use overterm_database::connection::{Connection, Kind as DatabaseKind, SslMode, StorageProvider};
use overterm_database::origin::{Origin, Place};

use super::client::{self, ClientKind};
use super::image_env::{EnvReader, ImageEnv};
use super::refusal::{Refusal, started_port};
use crate::endpoint::{Address, Endpoint};
use crate::models::{ContainerDetail, ContainerState, ContainerSummary};
use crate::stats::PublishedPort;

/// The id of a connection guessed and not yet saved: saving gives it one.
pub const UNSAVED_ID: &str = "00000000-0000-0000-0000-000000000000";

#[derive(Clone, Debug, PartialEq)]
pub struct Guess {
    pub connection: Connection,
    /// From the container's env — goes to the form, then the keychain.
    pub password: Option<String>,
    /// Said in the form: what the env keeps in a secret's file, left to type.
    pub note: Option<String>,
}

/// The kind an image is, and the port it serves on inside: the same table as
/// its own client's, so a tool named after a database — PostgREST, an
/// exporter, a keeper — is none.
pub fn kind_of_image(image: &str) -> Option<(DatabaseKind, i64)> {
    kind_of_readings(&client::readings(&client::components(image)))
}

fn kind_of_readings(readings: &[Vec<String>]) -> Option<(DatabaseKind, i64)> {
    for (index, words) in readings.iter().enumerate() {
        if let Some(found) = client::kind_of_words(words) {
            return found.database();
        }
        let words: BTreeSet<&str> = words.iter().map(String::as_str).collect();
        // Only a name's own last words for a common one (`tempo`), never its
        // registry's path.
        let found =
            PANEL_ONLY.iter().find(|it| (index == 0 || !it.by_last_words) && (it.matches)(&words));
        if let Some(found) = found {
            return Some((found.kind, found.port));
        }
    }
    None
}

type Words<'a> = BTreeSet<&'a str>;

fn any(words: &Words, these: &[&str]) -> bool {
    these.iter().any(|it| words.contains(it))
}

/// An image the panel speaks to that has no client of its own to run in the
/// container.
pub struct PanelOnly {
    pub kind: DatabaseKind,
    pub port: i64,
    /// Known by the image's last component alone.
    pub by_last_words: bool,
    pub matches: fn(&Words) -> bool,
}

/// What ships beside a project whose name is a database's: `loki-canary`,
/// `tempo-query`, `prometheus-adapter`.
const BESIDE: &[&str] = &[
    "canary",
    "driver",
    "query",
    "vulture",
    "cli",
    "mc",
    "reloader",
    "adapter",
    "gateway",
    "pushgateway",
    "webhook",
    "config",
    "build",
    "helper",
    "init",
    "setup",
    "job",
    "sdk",
    "rules",
    "console",
    "alertmanager",
    "dashboards",
];

const SEARCH_TOOLS: &[&str] = &["dashboards", "kibana", "logstash", "beat"];

macro_rules! only {
    ($kind:expr, $port:expr, $name:literal) => {
        PanelOnly {
            kind: $kind,
            port: $port,
            by_last_words: true,
            matches: |words| words.contains($name) && !any(words, BESIDE),
        }
    };
}

macro_rules! named {
    ($kind:expr, $port:expr, $names:expr) => {
        PanelOnly {
            kind: $kind,
            port: $port,
            by_last_words: false,
            matches: |words| any(words, $names),
        }
    };
}

/// Elasticsearch and OpenSearch — never Dashboards or Kibana —, Oracle, Kafka
/// and what runs beside it, InfluxDB, DynamoDB Local, RabbitMQ — its
/// management API —, Prometheus, Loki, Tempo, MinIO, and the servers that
/// speak Redis' protocol.
pub const PANEL_ONLY: &[PanelOnly] = &[
    PanelOnly {
        kind: DatabaseKind::Opensearch,
        port: 9200,
        by_last_words: false,
        matches: |words| words.contains("opensearch") && !any(words, SEARCH_TOOLS),
    },
    PanelOnly {
        kind: DatabaseKind::Elasticsearch,
        port: 9200,
        by_last_words: false,
        matches: |words| words.contains("elasticsearch") && !any(words, SEARCH_TOOLS),
    },
    PanelOnly { kind: DatabaseKind::Oracle, port: 1521, by_last_words: false, matches: is_oracle },
    PanelOnly { kind: DatabaseKind::Kafka, port: 9092, by_last_words: false, matches: is_kafka },
    PanelOnly {
        kind: DatabaseKind::KafkaConnect,
        port: 8083,
        by_last_words: false,
        matches: is_kafka_connect,
    },
    PanelOnly { kind: DatabaseKind::Ksqldb, port: 8088, by_last_words: false, matches: is_ksqldb },
    named!(DatabaseKind::Influxdb, 8086, &["influxdb", "influxdb3"]),
    named!(DatabaseKind::Dynamodb, 8000, &["dynamodb"]),
    named!(DatabaseKind::Rabbitmq, 15672, &["rabbitmq"]),
    only!(DatabaseKind::Prometheus, 9090, "prometheus"),
    only!(DatabaseKind::Loki, 3100, "loki"),
    only!(DatabaseKind::Tempo, 3200, "tempo"),
    only!(DatabaseKind::S3, 9000, "minio"),
    only!(DatabaseKind::Redis, 6379, "keydb"),
    only!(DatabaseKind::Redis, 6379, "dragonfly"),
];

/// What a container's database is called: a kind's title, MinIO by its own name.
pub fn title(kind: DatabaseKind) -> &'static str {
    if kind == DatabaseKind::S3 { "MinIO" } else { kind.title() }
}

/// Every database a container is known as, once each, by name.
pub fn spoken() -> Vec<&'static str> {
    let clients = ClientKind::ALL.into_iter().filter_map(|it| it.database().map(|it| it.0));
    let mut titles: Vec<&'static str> = Vec::new();
    for kind in clients.chain(PANEL_ONLY.iter().map(|it| it.kind)) {
        if !titles.contains(&title(kind)) {
            titles.push(title(kind));
        }
    }
    titles
}

/// A Kafka broker's images: Apache's, Bitnami's, Confluent's (`cp-kafka`)
/// and Redpanda's — never Connect, a schema registry, a REST proxy, ksqlDB,
/// ZooKeeper or a UI beside them.
pub fn is_kafka(words: &Words) -> bool {
    const BESIDE: &[&str] = &[
        "connect",
        "schema",
        "registry",
        "rest",
        "ksqldb",
        "ksql",
        "zookeeper",
        "mirrormaker",
        "console",
        "kafdrop",
        "akhq",
        "cruise",
        "control",
        "center",
        "lenses",
        "streams",
    ];
    // Words are split at - _ and .: `cp-kafka` is cp and kafka.
    !any(words, BESIDE) && (words.contains("kafka") || words.contains("redpanda"))
}

/// Kafka Connect's images — Confluent's, Debezium's, Bitnami's — its REST API
/// on 8083; never MirrorMaker or a UI beside it.
pub fn is_kafka_connect(words: &Words) -> bool {
    words.contains("connect")
        && !any(words, &["mirrormaker", "ui", "console", "cli"])
        && any(words, &["kafka", "debezium", "cp"])
}

/// ksqlDB's server images — its REST API on 8088; never its CLI.
pub fn is_ksqldb(words: &Words) -> bool {
    any(words, &["ksqldb", "ksql"]) && !any(words, &["cli", "ui"])
}

/// Oracle Database's images: gvenzl's (`oracle-free`, `oracle-xe`), Oracle's
/// own registry's (`database/free`, `database/express`, `database/enterprise`
/// — the registry is dropped from the words) and the GitHub build's
/// (`oracle/database`). "oracle" alone is no database: Oracle Linux, GraalVM.
pub fn is_oracle(words: &Words) -> bool {
    const EDITIONS: &[&str] = &["free", "xe", "express", "enterprise", "ee", "se", "se2"];
    if words.contains("oracle") {
        return any(words, EDITIONS) || words.contains("database");
    }
    words.contains("database") && any(words, &["free", "express", "enterprise"])
}

/// A container's, by the same rule as its client's: a compose project's name
/// in its image says nothing, and an image listed by its ID is known by
/// `reference` (inspect's `Config.Image`). One Compose built from a database's
/// image is known by its service's name, its port, and its env once `detail`
/// is read.
pub fn kind_of(
    container: &ContainerSummary,
    reference: Option<&str>,
    detail: Option<&ContainerDetail>,
) -> Option<(DatabaseKind, i64)> {
    let components = client::image_components(container, reference)?;
    kind_of_readings(&client::readings(&components))
        .or_else(|| client::kind_of(container, reference, detail)?.database())
}

/// What its connection is called: its compose project and service, else its name.
pub fn connection_name(container: &ContainerSummary) -> String {
    let named: Vec<&str> =
        [container.compose_project(), container.compose_service()].into_iter().flatten().collect();
    if named.is_empty() { container.name() } else { named.join(" ") }
}

/// Where a connection made of it came from: its compose service and project's
/// folder, else its name. None for a one-off or a pod's container, which
/// nothing finds again.
pub fn origin(container: &ContainerSummary, endpoint: Option<&Endpoint>) -> Option<Origin> {
    if container.is_one_off() || container.label("io.kubernetes.pod.name").is_some() {
        return None;
    }
    let engine = endpoint.and_then(Endpoint::remote_host).map(str::to_owned);
    let (Some(project), Some(service)) = (container.compose_project(), container.compose_service())
    else {
        return Some(Origin::new(Place::Container { name: container.name() }, engine));
    };
    Some(Origin::new(
        Place::Compose {
            project: project.to_owned(),
            service: service.to_owned(),
            folder: compose_folder(container),
        },
        engine,
    ))
}

/// Its compose project's working folder — its first file's, when its labels
/// name no other.
pub fn compose_folder(container: &ContainerSummary) -> String {
    let file = container
        .label("com.docker.compose.project.config_files")
        .and_then(|it| it.split(',').find(|it| !it.is_empty()));
    let folder = container.compose_working_dir().map(str::to_owned).or_else(|| file.map(parent));
    folder.map(|it| checkouts::key(&it)).unwrap_or_default()
}

/// `NSString.deletingLastPathComponent`: what is before the last `/`, trailing
/// ones aside.
fn parent(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return if path.starts_with('/') { "/".into() } else { String::new() };
    }
    match trimmed.rfind('/') {
        Some(0) => "/".into(),
        Some(at) => trimmed[..at].trim_end_matches('/').to_owned(),
        None => String::new(),
    }
}

pub fn guess(
    container: &ContainerSummary,
    env: &[(String, String)],
    endpoint: Option<&Endpoint>,
    reference: Option<&str>,
) -> Option<Guess> {
    find(container, env, endpoint, reference, None).ok()
}

/// The connection, or why there is none. `detail`: its inspect, which says
/// how the server was started and what network it is on.
pub fn find(
    container: &ContainerSummary,
    env: &[(String, String)],
    endpoint: Option<&Endpoint>,
    reference: Option<&str>,
    detail: Option<&ContainerDetail>,
) -> Result<Guess, Refusal> {
    let client = client::kind_of(container, reference, detail);
    let Some((kind, usual)) = kind_of(container, reference, detail) else {
        return Err(Refusal::NotADatabase(client));
    };
    let state = container.container_state();
    if state != ContainerState::Running {
        return Err(Refusal::NotRunning(state));
    }
    let names = client.map(ImageEnv::of_client).unwrap_or_else(|| ImageEnv::of_kind(kind));
    let mut env = EnvReader::new(env);
    let command: Vec<String> = detail
        .map(|it| {
            let config = &it.config;
            config.entrypoint.iter().chain(config.cmd.iter()).flatten().cloned().collect()
        })
        .unwrap_or_default();
    let inside = started_port(kind, &command)
        .or_else(|| env.read(&names.port, "port").and_then(|it| swift_int(&it)))
        .unwrap_or(usual);
    let ports: Vec<PublishedPort> =
        PublishedPort::of(container.ports.as_deref().unwrap_or(&[]), None)
            .into_iter()
            .filter(|it| it.proto == "tcp")
            .collect();
    let Some(published) = ports.iter().find(|it| it.container_port == inside) else {
        let mode = detail
            .and_then(|it| it.host_config.as_ref())
            .and_then(|it| it.network_mode.clone())
            .unwrap_or_default();
        if mode == "host" || mode == "none" || mode.starts_with("container:") {
            return Err(Refusal::Network { mode, kind, port: inside });
        }
        let instead: BTreeSet<i64> = ports.iter().map(|it| it.container_port).collect();
        return Err(Refusal::NotPublished {
            kind,
            port: inside,
            instead: instead.into_iter().collect(),
        });
    };
    let mut connection = Connection::new(UNSAVED_ID, connection_name(container), kind);
    connection.origin = origin(container, endpoint);
    // Its addressing and region first: the provider's own endpoint gives way
    // to the port below.
    if kind == DatabaseKind::S3 {
        connection.apply(StorageProvider::Minio);
    }
    connection.host = published.host_ip.clone().unwrap_or_else(|| "127.0.0.1".into());
    connection.port = Some(published.host_port);
    let loopback =
        published.host_ip.as_deref().is_some_and(|it| ["127.0.0.1", "::1"].contains(&it));
    match endpoint.map(|it| &it.address) {
        Some(Address::Ssh(target)) if kind.uses_server() => {
            connection.ssh_enabled = true;
            connection.ssh_host = target.host.clone();
            connection.ssh_user = target.user.clone().unwrap_or_default();
            connection.ssh_port = Some(target.port.unwrap_or(22));
        }
        Some(Address::Ssh(target)) => {
            // Storage has no tunnel: only a port open to the network.
            if loopback {
                return Err(Refusal::HostLoopback {
                    kind,
                    port: published.host_port,
                    host: target.host.clone(),
                });
            }
            connection.host = published.host_ip.clone().unwrap_or_else(|| target.host.clone());
        }
        Some(Address::Tcp { .. }) => {
            if let Some(host) = endpoint.and_then(Endpoint::remote_host) {
                // Bound to that host's own loopback: only the host reaches
                // it, and 127.0.0.1 here is this computer.
                if loopback {
                    return Err(Refusal::HostLoopback {
                        kind,
                        port: published.host_port,
                        host: host.to_owned(),
                    });
                }
                connection.host = published.host_ip.clone().unwrap_or_else(|| host.to_owned());
            }
        }
        _ => {}
    }
    let given = |env: &EnvReader, names: &[&str]| env.is_given(names);
    let mut password: Option<String> = None;
    match kind {
        DatabaseKind::Postgres => {
            // Its database is named after POSTGRES_USER unless the env says;
            // Bitnami's is `postgres` whoever the user.
            let user = env.read(&names.user, "user");
            let user_given = given(&env, &names.user);
            password = env.read(&names.password, "password");
            let database = env.read(&names.database, "database");
            connection.user =
                user.unwrap_or_else(|| if user_given { "" } else { "postgres" }.into());
            connection.database = database.unwrap_or_else(|| {
                if given(&env, &names.database) {
                    String::new()
                } else if let Some(user) = env.get("POSTGRES_USER") {
                    user.to_owned()
                } else if given(&env, &["POSTGRES_USER"]) {
                    String::new()
                } else {
                    "postgres".into()
                }
            });
            // A local container speaks no TLS.
            connection.ssl_mode = SslMode::Disable;
        }
        DatabaseKind::Mysql | DatabaseKind::Mariadb => {
            // The image makes the app's user only given its password too.
            if given(&env, &names.user) && given(&env, &names.password) {
                connection.user = env.read(&names.user, "user").unwrap_or_default();
                password = env.read(&names.password, "password");
            } else {
                connection.user = "root".into();
                password = env.read(&names.root_password, "password");
            }
            connection.database = env.read(&names.database, "database").unwrap_or_default();
            connection.ssl_mode = SslMode::Disable;
        }
        DatabaseKind::Clickhouse => {
            let user = env.read(&names.user, "user");
            connection.user = user
                .unwrap_or_else(|| if given(&env, &names.user) { "" } else { "default" }.into());
            password = env.read(&names.password, "password");
            connection.database =
                env.read(&names.database, "database").unwrap_or_else(|| "default".into());
        }
        DatabaseKind::Redis => {
            // The official image has no password of its own; Bitnami's say
            // theirs here. One given as `--requirepass` is asked for.
            password = env.read(&names.password, "password");
            connection.ssl_mode = SslMode::Disable;
        }
        DatabaseKind::Elasticsearch => {
            // 8's image turns security on — the `elastic` user, TLS with a
            // certificate of its own — unless the env turns it off.
            let off = |env: &EnvReader, name: &str| {
                env.get(name).is_some_and(|it| it.to_lowercase() == "false")
            };
            let security = !off(&env, "xpack.security.enabled");
            let tls = security
                && !off(&env, "xpack.security.http.ssl.enabled")
                && major_tag(reference.unwrap_or(&container.image)) >= 8;
            if security {
                connection.user = "elastic".into();
                password = env.read(&names.password, "password");
            }
            connection.ssl_mode = if tls { SslMode::Require } else { SslMode::Disable };
        }
        DatabaseKind::Opensearch => {
            // The security plugin: `admin`, its demo certificate — unless disabled.
            let on = |env: &EnvReader, name: &str| {
                env.get(name).is_some_and(|it| it.to_lowercase() == "true")
            };
            let disabled =
                on(&env, "DISABLE_SECURITY_PLUGIN") || on(&env, "plugins.security.disabled");
            if !disabled {
                connection.user = "admin".into();
                password = env.read(&names.password, "password");
            }
            connection.ssl_mode = if disabled { SslMode::Disable } else { SslMode::Require };
        }
        DatabaseKind::Neo4j => {
            // NEO4J_AUTH is `user/password`, or `none`.
            let auth = env.read(&names.auth, "user and password");
            match auth.as_deref() {
                Some(auth) if auth != "none" && auth.contains('/') => {
                    let (user, secret) = auth.split_once('/').unwrap_or((auth, ""));
                    connection.user = user.to_owned();
                    password = Some(secret.to_owned());
                }
                Some("none") => connection.user = String::new(),
                _ => connection.user = "neo4j".into(),
            }
            connection.ssl_mode = SslMode::Disable;
        }
        DatabaseKind::Influxdb => {
            connection.ssl_mode = SslMode::Disable;
            if let Some(org) = env.get("DOCKER_INFLUXDB_INIT_ORG").map(str::to_owned) {
                // 2.x's setup: its org, bucket and — when given — the admin token.
                connection.location = "2".into();
                connection.project = org;
                connection.database =
                    env.get("DOCKER_INFLUXDB_INIT_BUCKET").unwrap_or_default().to_owned();
                password = env.read(&["DOCKER_INFLUXDB_INIT_ADMIN_TOKEN"], "admin token");
            } else if let Some(database) = env.get("INFLUXDB_DB").map(str::to_owned) {
                // 1.x's: its database, the admin or the user it made.
                connection.location = "1".into();
                connection.database = database;
                if let Some(user) = env.get("INFLUXDB_ADMIN_USER").map(str::to_owned) {
                    connection.user = user;
                    password = env.read(&["INFLUXDB_ADMIN_PASSWORD"], "password");
                } else if let Some(user) = env.get("INFLUXDB_USER").map(str::to_owned) {
                    connection.user = user;
                    password = env.read(&["INFLUXDB_USER_PASSWORD"], "password");
                }
            }
        }
        DatabaseKind::Rabbitmq => {
            // The official image's variables, else Bitnami's; without them
            // `guest`, which the image lets in from outside.
            connection.ssl_mode = SslMode::Disable;
            if given(&env, &names.user) {
                connection.user = env.read(&names.user, "user").unwrap_or_default();
                password = env.read(&names.password, "password");
            } else {
                connection.user = "guest".into();
                password = Some("guest".into());
            }
            connection.database =
                env.read(&names.database, "virtual host").unwrap_or_else(|| "/".into());
        }
        DatabaseKind::Oracle => {
            // gvenzl's: the app's user in the default pluggable database (and
            // ORACLE_DATABASE's), else SYSTEM with ORACLE_PASSWORD; Oracle's
            // own images: SYSTEM with ORACLE_PWD.
            let words = client::image_words(container, reference).unwrap_or_default();
            let has = |word: &str| words.iter().any(|it| it == word);
            if given(&env, &names.user) && given(&env, &names.password) {
                connection.user = env.read(&names.user, "user").unwrap_or_default();
                password = env.read(&names.password, "password");
            } else {
                connection.user = "system".into();
                password = env.read(&names.root_password, "password");
            }
            let xe = has("xe") || has("express");
            let edition = if has("free") {
                "FREEPDB1"
            } else if xe {
                if has("11g") { "XE" } else { "XEPDB1" }
            } else {
                "ORCLPDB1"
            };
            // ORACLE_DATABASE may list several: the first.
            let named = env.read(&names.database, "database").map(|it| {
                it.split(',').find(|it| !it.is_empty()).map(str::to_owned).unwrap_or(it.clone())
            });
            connection.database = named.unwrap_or_else(|| edition.into());
            connection.ssl_mode = SslMode::Disable;
        }
        DatabaseKind::Dynamodb => {
            // DynamoDB Local: any credentials, its tables a region's.
            connection.ssl_mode = SslMode::Disable;
            connection.location = env
                .get("AWS_REGION")
                .or_else(|| env.get("AWS_DEFAULT_REGION"))
                .unwrap_or("us-east-1")
                .to_owned();
        }
        DatabaseKind::Mongodb => {
            // The official image's root user lives in admin; Bitnami's app
            // user in its own database, its root in admin.
            connection.database = env.read(&names.database, "database").unwrap_or_default();
            if given(&env, &names.user)
                && given(&env, &names.password)
                && !connection.database.is_empty()
            {
                connection.user = env.read(&names.user, "user").unwrap_or_default();
                password = env.read(&names.password, "password");
                connection.auth_source = connection.database.clone();
            } else if given(&env, &names.root_user) || given(&env, &names.root_password) {
                let user = env.read(&names.root_user, "user");
                connection.user = user.unwrap_or_else(|| {
                    if given(&env, &names.root_user) { "" } else { "root" }.into()
                });
                password = env.read(&names.root_password, "password");
                connection.auth_source = "admin".into();
            }
            connection.ssl_mode = SslMode::Disable;
        }
        // A local worker's or server's REST API: plain, no user unless a
        // proxy in front asks for one. A local broker's plaintext listener;
        // one that signs in names its users in a JAAS file, not the env.
        // Prometheus, Loki and Tempo: plain, and no user of their own.
        DatabaseKind::KafkaConnect
        | DatabaseKind::Ksqldb
        | DatabaseKind::Kafka
        | DatabaseKind::Prometheus
        | DatabaseKind::Loki
        | DatabaseKind::Tempo => connection.ssl_mode = SslMode::Disable,
        DatabaseKind::S3 => {
            // MinIO's: its root user is an access key, minioadmin's unless
            // the env says; Bitnami's image has another default.
            let bitnami = client::image_words(container, reference)
                .is_some_and(|it| it.iter().any(|word| word == "bitnami"));
            let user = env.read(&names.user, "access key");
            connection.user = user.unwrap_or_else(|| {
                if bitnami || given(&env, &names.user) { "" } else { "minioadmin" }.into()
            });
            password = env.read(&names.password, "secret key").or_else(|| {
                (!(bitnami || given(&env, &names.password))).then(|| "minioadmin".into())
            });
        }
        _ => return Err(Refusal::NotADatabase(client)),
    }
    Ok(Guess { connection, password, note: env.note() })
}

/// Swift's `Int(text)`.
fn swift_int(text: &str) -> Option<i64> {
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    if digits.is_empty() || !digits.bytes().all(|it| it.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

/// An image's tag's major version (`elasticsearch:7.17.10` → 7); a tag that
/// isn't a version (`latest`) the newest, so `i64::MAX`.
pub fn major_tag(image: &str) -> i64 {
    let name = image.split('@').find(|it| !it.is_empty()).unwrap_or(image);
    let Some(last) = name.split('/').rfind(|it| !it.is_empty()) else { return i64::MAX };
    let Some(colon) = last.rfind(':') else { return i64::MAX };
    let digits: String = last[colon + 1..].chars().take_while(|it| it.is_numeric()).collect();
    swift_int(&digits).unwrap_or(i64::MAX)
}
