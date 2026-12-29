//! Each kind's driver made from a saved connection (Swift's
//! `DatabaseDrivers.make` and `.open`): its secrets from the keychain handed
//! in, an AWS profile resolved to keys, and — when the connection names a
//! bastion — the driver aimed at its SSH tunnel's local end, TLS still
//! checking the database's own name.
//!
//! DuckDB built without its library says so when it connects; storage has
//! its own client.

use std::path::PathBuf;
use std::sync::Arc;

use futures::channel::oneshot;
use overterm_database::connection::{ClientCertificate, Connection, Kind};
use overterm_database::driver::Driver;
use overterm_database::result::DatabaseError;
use overterm_database::tunnel::{self, Kept, Ssh, Tunnels};
use overterm_database_duckdb::{DuckDbConfig, DuckDbDriver};
use overterm_database_http::aws::AwsProfiles;
use overterm_database_http::bigquery::{self, BigQuery, Gcloud};
use overterm_database_http::clickhouse::ClickHouse;
use overterm_database_http::connect::KafkaConnect;
use overterm_database_http::dynamo::DynamoDb;
use overterm_database_http::http::AwsCredentials;
use overterm_database_http::influx::InfluxDb;
use overterm_database_http::ksql::KsqlDb;
use overterm_database_http::neo4j::Neo4j;
use overterm_database_http::observability::Observability;
use overterm_database_http::rabbit::RabbitMq;
use overterm_database_http::search::Search;
use overterm_database_http::storage::Storage;
use overterm_database_kafka::identity::ClientIdentity;
use overterm_database_kafka::oauth::OAuth;
use overterm_database_kafka::schema::Registry;
use overterm_database_kafka::{KafkaConfig, KafkaDriver};
use overterm_database_mongo::dns::Resolver;
use overterm_database_mongo::{MongoConfig, MongoDriver};
use overterm_database_mysql::{MySqlConfig, MySqlDriver};
use overterm_database_oracle::{OracleConfig, OracleDriver};
use overterm_database_postgres::{PostgresConfig, PostgresDriver};
use overterm_database_redis::{RedisConfig, RedisDriver};
use overterm_database_sqlite::{SqliteConfig, SqliteDriver};
use overterm_net::Net;
use overterm_platform::process::{Cancel, Processes};
use tokio::runtime::Handle;
use zeroize::Zeroizing;

/// What a connection's secrets are, from the keychain: never kept here.
#[derive(Clone, Default)]
pub struct Secrets {
    pub password: Option<Zeroizing<String>>,
    /// BigQuery's service account key.
    pub service_account: Option<Zeroizing<String>>,
    /// The SSH password or key passphrase.
    pub ssh: Option<Zeroizing<String>>,
    /// Kafka's mTLS: the PEM key or the PKCS#12 bundle (base64), and its
    /// passphrase (`SecretKind::ClientKey`, `ClientPassphrase`).
    pub client_key: Option<Zeroizing<String>>,
    pub client_passphrase: Option<Zeroizing<String>>,
    /// Kafka's Schema Registry password (`SecretKind::Registry`).
    pub registry: Option<Zeroizing<String>>,
}

/// What every driver is made with: the app's network, runtime and processes.
#[derive(Clone)]
pub struct Drivers {
    pub net: Net,
    /// The runtime the socket drivers (PostgreSQL, MySQL, Oracle, MongoDB, Kafka, Redis) run on.
    pub runtime: Handle,
    pub processes: Processes,
    /// The person's home: a SQLite file's `~`.
    pub home: PathBuf,
    /// How a bastion's ssh is started.
    pub ssh: Ssh,
    /// The tunnels open, for Activity and the quit.
    pub tunnels: Tunnels,
    pub aws: Arc<AwsProfiles>,
    pub gcloud: Option<Gcloud>,
    /// BigQuery's address: [`bigquery::API`], or a test's server.
    pub bigquery_api: String,
    /// Google Cloud Storage's address: [`overterm_database_http::storage::GCS_API`], or a test's.
    pub gcs_api: String,
    /// What answers `mongodb+srv://`'s DNS: [`overterm_database_mongo::dns::system`]
    /// (dnssd on macOS, else `/etc/resolv.conf`'s servers), or a test's.
    pub dns: Arc<dyn Resolver>,
}

/// A driver, and the tunnel it goes through — closed when this is dropped.
pub struct Opened {
    pub driver: Box<dyn Driver>,
    pub tunnel: Option<Kept>,
}

/// OAUTHBEARER's token source, when that is the connection's mechanism: the
/// client ID its user, the secret its password.
fn kafka_oauth(
    net: &Net,
    connection: &Connection,
    secrets: &Secrets,
) -> Result<Option<Arc<OAuth>>, DatabaseError> {
    if !connection.auth_source.trim().eq_ignore_ascii_case("OAUTHBEARER") {
        return Ok(None);
    }
    let secret = secrets.password.clone().unwrap_or_default();
    let made =
        OAuth::new(net, &connection.token_url, &connection.user, secret, &connection.oauth_scope)?;
    Ok(Some(Arc::new(made)))
}

/// Kafka's client certificate, when the connection names one: the PEM
/// chain's file under `home`, the key or bundle and passphrase the keychain's.
fn kafka_identity(
    connection: &Connection,
    secrets: &Secrets,
    home: &std::path::Path,
) -> Option<ClientIdentity> {
    if connection.client_certificate == ClientCertificate::None {
        return None;
    }
    Some(ClientIdentity {
        format: connection.client_certificate,
        chain_file: expanded(connection.client_certificate_file.trim(), home),
        stored: secrets.client_key.clone(),
        passphrase: secrets.client_passphrase.clone(),
    })
}

/// `~/…` as `home` makes it.
fn expanded(path: &str, home: &std::path::Path) -> PathBuf {
    match path.strip_prefix("~/") {
        Some(rest) => home.join(rest),
        None if path == "~" => home.to_owned(),
        None => PathBuf::from(path),
    }
}

impl Drivers {
    /// The driver for `connection` as it is — no tunnel opened. `server_name`:
    /// the name TLS checks where `connection`'s host is a tunnel's local end;
    /// `aws`: its AWS profile's keys, resolved.
    pub fn make(
        &self,
        connection: &Connection,
        secrets: &Secrets,
        server_name: Option<&str>,
        aws: Option<AwsCredentials>,
    ) -> Result<Box<dyn Driver>, DatabaseError> {
        let password = secrets.password.clone();
        let net = &self.net;
        let config = connection.clone();
        let port = |fallback: u16| {
            connection
                .port
                .and_then(|it| u16::try_from(it).ok())
                .or(connection.kind.default_port())
                .unwrap_or(fallback)
        };
        Ok(match connection.kind {
            Kind::Sqlite => Box::new(SqliteDriver::new(SqliteConfig {
                path: expanded(&connection.file_path, &self.home),
                read_only: connection.read_only,
            })),
            Kind::Postgres | Kind::Redshift => Box::new(PostgresDriver::new(
                PostgresConfig {
                    kind: connection.kind,
                    host: connection.host.clone(),
                    port: port(5432),
                    user: connection.user.clone(),
                    password,
                    database: connection.database.clone(),
                    ssl_mode: connection.ssl_mode,
                    ca_file: connection.ca_file.clone(),
                    server_name: server_name.map(str::to_owned),
                    read_only: connection.read_only,
                },
                self.runtime.clone(),
            )),
            Kind::Mysql | Kind::Mariadb => Box::new(MySqlDriver::new(
                MySqlConfig {
                    host: connection.host.clone(),
                    port: port(3306),
                    user: connection.user.clone(),
                    password,
                    database: connection.database.clone(),
                    ssl_mode: connection.ssl_mode,
                    ca_file: connection.ca_file.clone(),
                    server_name: server_name.map(str::to_owned),
                    read_only: connection.read_only,
                },
                self.runtime.clone(),
            )),
            Kind::Mongodb | Kind::Documentdb => Box::new(MongoDriver::new(
                MongoConfig {
                    kind: connection.kind,
                    host: connection.host.clone(),
                    port: connection.port.and_then(|it| u16::try_from(it).ok()),
                    srv: connection.srv,
                    user: connection.user.clone(),
                    password,
                    database: connection.database.clone(),
                    auth_source: connection.auth_source.clone(),
                    ssl_mode: connection.ssl_mode,
                    ca_file: connection.ca_file.clone(),
                    server_name: server_name.map(str::to_owned),
                    read_only: connection.read_only,
                },
                self.runtime.clone(),
                self.dns.clone(),
            )),
            Kind::Kafka => Box::new(KafkaDriver::new(
                KafkaConfig {
                    host: connection.host.clone(),
                    port: connection.port.and_then(|it| u16::try_from(it).ok()),
                    user: connection.user.clone(),
                    password,
                    kerberos_service: connection.kerberos_service.clone(),
                    mechanism: connection.auth_source.clone(),
                    ssl_mode: connection.ssl_mode,
                    ca_file: connection.ca_file.clone(),
                    server_name: server_name.map(str::to_owned),
                    read_only: connection.read_only,
                    // Through a tunnel only the address given is reachable.
                    one_address: connection.uses_tunnel(),
                    oauth: kafka_oauth(net, connection, secrets)?,
                    client_identity: kafka_identity(connection, secrets, &self.home),
                    registry: Registry::new(
                        net,
                        &connection.schema_registry,
                        &connection.registry_user,
                        secrets.registry.clone(),
                    )
                    .map(Arc::new),
                },
                self.runtime.clone(),
            )),
            Kind::Redis => Box::new(RedisDriver::new(
                RedisConfig {
                    host: connection.host.clone(),
                    port: port(6379),
                    user: connection.user.clone(),
                    password,
                    database: connection.database.clone(),
                    ssl_mode: connection.ssl_mode,
                    server_name: server_name.map(str::to_owned),
                    read_only: connection.read_only,
                },
                self.runtime.clone(),
            )),
            Kind::Clickhouse => Box::new(ClickHouse::new(net, config, password, server_name)?),
            Kind::Bigquery => Box::new(BigQuery::new(
                net,
                config,
                secrets.service_account.clone(),
                self.gcloud.clone(),
                &self.bigquery_api,
            )?),
            Kind::Prometheus | Kind::Loki | Kind::Tempo => {
                Box::new(Observability::new(net, config, password, server_name)?)
            }
            Kind::Elasticsearch | Kind::Opensearch => {
                Box::new(Search::new(net, config, password, aws, server_name)?)
            }
            Kind::Dynamodb => Box::new(DynamoDb::new(net, config, password, aws, server_name)?),
            Kind::Influxdb => Box::new(InfluxDb::new(net, config, password, server_name)?),
            Kind::Neo4j => Box::new(Neo4j::new(net, config, password, server_name)?),
            Kind::Rabbitmq => Box::new(RabbitMq::new(net, config, password, server_name)?),
            Kind::KafkaConnect => Box::new(KafkaConnect::new(net, config, password, server_name)?),
            Kind::Ksqldb => Box::new(KsqlDb::new(net, config, password, server_name)?),
            Kind::S3 | Kind::Gcs => Box::new(Storage::new(
                net,
                config,
                if connection.kind == Kind::Gcs {
                    secrets.service_account.clone()
                } else {
                    password
                },
                aws,
                self.gcloud.clone(),
                &self.gcs_api,
                server_name,
            )),
            Kind::Duckdb => Box::new(DuckDbDriver::new(DuckDbConfig {
                path: expanded(&connection.file_path, &self.home),
                read_only: connection.read_only,
            })),
            Kind::Oracle => Box::new(OracleDriver::new(
                OracleConfig {
                    host: connection.host.clone(),
                    port: connection.port.and_then(|it| u16::try_from(it).ok()),
                    user: connection.user.clone(),
                    password,
                    database: connection.database.clone(),
                    sid: connection.location == overterm_database_oracle::SID_MARKER,
                    ssl_mode: connection.ssl_mode,
                    ca_file: connection.ca_file.clone(),
                    server_name: server_name.map(str::to_owned),
                    read_only: connection.read_only,
                },
                self.runtime.clone(),
            )),
        })
    }

    /// The driver for `connection`, through its SSH tunnel when it has one,
    /// its AWS profile resolved first. Not connected yet: the caller
    /// connects.
    pub async fn open(
        &self,
        connection: &Connection,
        secrets: &Secrets,
    ) -> Result<Opened, DatabaseError> {
        let wants_aws = matches!(
            connection.kind,
            Kind::Elasticsearch | Kind::Opensearch | Kind::Dynamodb | Kind::S3
        );
        let aws = if wants_aws && !connection.aws_profile.is_empty() {
            Some(self.aws.resolve(&connection.aws_profile).await?)
        } else {
            None
        };
        if !connection.uses_tunnel() {
            return Ok(Opened { driver: self.make(connection, secrets, None, aws)?, tunnel: None });
        }
        // ssh's start blocks until its local end answers: on a thread of its own.
        let (answer, answered) = oneshot::channel();
        let (ssh, processes, wanted, secret) =
            (self.ssh.clone(), self.processes.clone(), connection.clone(), secrets.ssh.clone());
        std::thread::Builder::new()
            .name("overterm-tunnel".into())
            .spawn(move || {
                let opened = ssh.open(
                    &processes,
                    &wanted,
                    secret.as_deref().map(String::as_str),
                    &Cancel::new(),
                );
                let _ = answer.send(opened);
            })
            .map_err(|error| DatabaseError::failed(format!("ssh couldn't start: {error}")))?;
        let opened = answered.await.map_err(|_| DatabaseError::failed("ssh couldn't start."))??;
        let kept = self.tunnels.keep(opened);
        let (local, name) = tunnel::through(connection, kept.tunnel().local_port());
        let driver = self.make(&local, secrets, Some(&name), aws)?;
        Ok(Opened { driver, tunnel: Some(kept) })
    }
}

/// BigQuery's own address, for [`Drivers::bigquery_api`].
pub const BIGQUERY_API: &str = bigquery::API;
