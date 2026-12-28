//! The variables a database's image reads its user, password, database and
//! port from (`DatabaseImageEnv`) — one table, a row a kind, for everyone who
//! asks: the connection guessed from a container (by value), its own client
//! run inside it (by name, expanded there) and a pod's (from the spec). In
//! each list the first name given wins: the official image's, then Bitnami's
//! and Red Hat's. Each may come as `<name>_FILE`, a secret's file.

use std::collections::HashMap;

use crate::connection::Kind as DatabaseKind;
use crate::image::ClientKind;

/// The names an image is told things by.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImageEnv {
    pub user: Vec<&'static str>,
    pub password: Vec<&'static str>,
    pub database: Vec<&'static str>,
    /// The administrator's, where the image makes an app's user beside it.
    pub root_user: Vec<&'static str>,
    pub root_password: Vec<&'static str>,
    /// The port it listens on inside, when the image can be told another.
    pub port: Vec<&'static str>,
    /// `user/password` in one, or `none`: Neo4j's.
    pub auth: Vec<&'static str>,
    /// What the image itself sets, whoever runs it: a container that has one
    /// was built from it.
    pub marks: Vec<&'static str>,
}

impl ImageEnv {
    /// Every name it is told something by.
    pub fn all(&self) -> Vec<&'static str> {
        [
            &self.user,
            &self.password,
            &self.database,
            &self.root_user,
            &self.root_password,
            &self.port,
            &self.auth,
        ]
        .into_iter()
        .flatten()
        .copied()
        .collect()
    }

    pub fn of_client(kind: ClientKind) -> ImageEnv {
        let v = |names: &[&'static str]| names.to_vec();
        match kind {
            ClientKind::Postgres => ImageEnv {
                user: v(&["POSTGRES_USER", "POSTGRESQL_USERNAME", "POSTGRESQL_USER"]),
                password: v(&["POSTGRES_PASSWORD", "POSTGRESQL_PASSWORD"]),
                database: v(&["POSTGRES_DB", "POSTGRESQL_DATABASE", "POSTGRES_DATABASE"]),
                port: v(&["PGPORT", "POSTGRESQL_PORT_NUMBER"]),
                marks: v(&["PGDATA", "PG_MAJOR"]),
                ..ImageEnv::default()
            },
            ClientKind::Mysql => ImageEnv {
                user: v(&["MYSQL_USER"]),
                password: v(&["MYSQL_PASSWORD"]),
                database: v(&["MYSQL_DATABASE"]),
                root_password: v(&["MYSQL_ROOT_PASSWORD"]),
                port: v(&["MYSQL_TCP_PORT", "MYSQL_PORT_NUMBER"]),
                marks: v(&["MYSQL_MAJOR", "MYSQL_SHELL_VERSION"]),
                ..ImageEnv::default()
            },
            // Its images take MySQL's names too.
            ClientKind::Mariadb => ImageEnv {
                user: v(&["MARIADB_USER", "MYSQL_USER"]),
                password: v(&["MARIADB_PASSWORD", "MYSQL_PASSWORD"]),
                database: v(&["MARIADB_DATABASE", "MYSQL_DATABASE"]),
                root_password: v(&["MARIADB_ROOT_PASSWORD", "MYSQL_ROOT_PASSWORD"]),
                port: v(&["MARIADB_PORT_NUMBER", "MYSQL_TCP_PORT"]),
                marks: v(&["MARIADB_VERSION"]),
                ..ImageEnv::default()
            },
            // The official image has no password of its own; these are Bitnami's.
            ClientKind::Redis => ImageEnv {
                password: v(&["REDIS_PASSWORD"]),
                port: v(&["REDIS_PORT_NUMBER"]),
                marks: v(&["REDIS_VERSION", "REDIS_DOWNLOAD_URL"]),
                ..ImageEnv::default()
            },
            ClientKind::Valkey => ImageEnv {
                password: v(&["VALKEY_PASSWORD", "REDIS_PASSWORD"]),
                port: v(&["VALKEY_PORT_NUMBER"]),
                marks: v(&["VALKEY_VERSION", "VALKEY_DOWNLOAD_URL"]),
                ..ImageEnv::default()
            },
            // The official image makes a root user, in admin; Bitnami's an
            // app's too, in its own database.
            ClientKind::Mongo => ImageEnv {
                user: v(&["MONGODB_USERNAME"]),
                password: v(&["MONGODB_PASSWORD"]),
                database: v(&["MONGO_INITDB_DATABASE", "MONGODB_DATABASE"]),
                root_user: v(&["MONGO_INITDB_ROOT_USERNAME", "MONGODB_ROOT_USER"]),
                root_password: v(&["MONGO_INITDB_ROOT_PASSWORD", "MONGODB_ROOT_PASSWORD"]),
                port: v(&["MONGODB_PORT_NUMBER"]),
                marks: v(&["MONGO_MAJOR", "MONGO_VERSION"]),
                ..ImageEnv::default()
            },
            ClientKind::Clickhouse => ImageEnv {
                user: v(&["CLICKHOUSE_USER", "CLICKHOUSE_ADMIN_USER"]),
                password: v(&["CLICKHOUSE_PASSWORD", "CLICKHOUSE_ADMIN_PASSWORD"]),
                database: v(&["CLICKHOUSE_DB"]),
                port: v(&["CLICKHOUSE_HTTP_PORT"]),
                ..ImageEnv::default()
            },
            ClientKind::Cassandra => {
                ImageEnv { user: v(&["CASSANDRA_USER"]), ..ImageEnv::default() }
            }
            ClientKind::Neo4j => ImageEnv {
                auth: v(&["NEO4J_AUTH"]),
                marks: v(&["NEO4J_EDITION"]),
                ..ImageEnv::default()
            },
            ClientKind::Mssql => ImageEnv {
                password: v(&["MSSQL_SA_PASSWORD", "SA_PASSWORD"]),
                ..ImageEnv::default()
            },
        }
    }

    /// The kinds the panel speaks whose images have no client to run inside.
    pub fn of_kind(kind: DatabaseKind) -> ImageEnv {
        let v = |names: &[&'static str]| names.to_vec();
        match kind {
            DatabaseKind::Elasticsearch => ImageEnv {
                password: v(&["ELASTIC_PASSWORD", "ELASTICSEARCH_PASSWORD"]),
                ..ImageEnv::default()
            },
            DatabaseKind::Opensearch => ImageEnv {
                password: v(&["OPENSEARCH_INITIAL_ADMIN_PASSWORD", "OPENSEARCH_PASSWORD"]),
                ..ImageEnv::default()
            },
            DatabaseKind::Rabbitmq => ImageEnv {
                user: v(&["RABBITMQ_DEFAULT_USER", "RABBITMQ_USERNAME"]),
                password: v(&["RABBITMQ_DEFAULT_PASS", "RABBITMQ_PASSWORD"]),
                database: v(&["RABBITMQ_DEFAULT_VHOST", "RABBITMQ_VHOST"]),
                port: v(&["RABBITMQ_MANAGEMENT_PORT_NUMBER"]),
                ..ImageEnv::default()
            },
            DatabaseKind::Oracle => ImageEnv {
                user: v(&["APP_USER"]),
                password: v(&["APP_USER_PASSWORD"]),
                database: v(&["ORACLE_DATABASE", "ORACLE_PDB"]),
                root_password: v(&["ORACLE_PASSWORD", "ORACLE_PWD"]),
                ..ImageEnv::default()
            },
            // MinIO's, then the names it had before 2021.
            DatabaseKind::S3 => ImageEnv {
                user: v(&["MINIO_ROOT_USER", "MINIO_ACCESS_KEY"]),
                password: v(&["MINIO_ROOT_PASSWORD", "MINIO_SECRET_KEY"]),
                port: v(&["MINIO_API_PORT_NUMBER"]),
                ..ImageEnv::default()
            },
            _ => ImageEnv::default(),
        }
    }
}

/// A container's env read by those names: a value as it stands, one kept in
/// a secret's file (`<name>_FILE`) noted and never read. Each name is tried
/// bare, then with `_FILE`, before the next — the order Docker's own client reads them in.
pub struct EnvReader {
    values: HashMap<String, String>,
    /// What a file holds, and the variable that names the file.
    files: Vec<(&'static str, String)>,
}

impl EnvReader {
    /// The last of a name given twice wins.
    pub fn new(env: &[(String, String)]) -> EnvReader {
        EnvReader { values: env.iter().cloned().collect(), files: Vec::new() }
    }

    /// Its value, when it has one that isn't empty.
    pub fn get(&self, name: &str) -> Option<&str> {
        self.values.get(name).map(String::as_str).filter(|it| !it.is_empty())
    }

    pub fn is_given(&self, names: &[&str]) -> bool {
        names.iter().any(|it| self.get(it).is_some() || self.get(&format!("{it}_FILE")).is_some())
    }

    /// The first of `names` given: its value, or None with the file noted as
    /// holding `what`.
    pub fn read(&mut self, names: &[&str], what: &'static str) -> Option<String> {
        for name in names {
            if let Some(value) = self.get(name) {
                return Some(value.to_owned());
            }
            let file = format!("{name}_FILE");
            if self.get(&file).is_some() {
                self.files.push((what, file));
                return None;
            }
        }
        None
    }

    /// What the form says of them.
    pub fn note(&self) -> Option<String> {
        let (what, name) = self.files.first()?;
        if self.files.len() == 1 {
            return Some(format!(
                "Its {what} is in a secret file ({name}), which Overterm doesn't read: type it."
            ));
        }
        let whats: Vec<String> = self.files.iter().map(|(what, _)| (*what).to_owned()).collect();
        let names: Vec<&str> = self.files.iter().map(|(_, name)| name.as_str()).collect();
        Some(format!(
            "Its {} are in secret files ({}), which Overterm doesn't read: type them.",
            and_list(&whats),
            names.join(", ")
        ))
    }
}

/// A list as `ListFormatter` says it in English: `a`, `a and b`, `a, b, and c`.
fn and_list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [one, two] => format!("{one} and {two}"),
        [rest @ .., last] => format!("{}, and {last}", rest.join(", ")),
    }
}
