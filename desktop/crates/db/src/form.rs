//! What the connection form asks for a kind, in its order, and what a row
//! reads and writes of the connection (Swift's `DatabaseConnectionForm`'s
//! fields, `DatabaseConnection.problem`). Pure: the sheet draws these rows.
//!
//! A secret is never a field of the connection: a row of [`Row::Secret`]
//! names the keychain's kind, and the sheet keeps what is typed in memory
//! until Save hands it to the store.

use overterm_database::connection::{
    AgentAccess, BigQueryAuth, ClientCertificate, Connection, Kind, SslMode, StorageProvider,
};
use overterm_database::store::SecretKind;

/// A text the connection keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Text {
    Name,
    Host,
    Port,
    User,
    Database,
    File,
    Project,
    Location,
    BasePath,
    AuthSource,
    CaFile,
    Group,
    SshHost,
    SshPort,
    SshUser,
    SshKey,
    Registry,
    RegistryUser,
    TokenUrl,
    Scope,
    KerberosService,
    CertificateFile,
    AwsProfile,
}

/// A switch the connection keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Flag {
    ReadOnly,
    Production,
    Ssh,
    Srv,
    InMemory,
    SeesSecrets,
    PathStyle,
    Https,
}

/// Every switch, for a scenario to name one.
pub const FLAGS: [Flag; 8] = [
    Flag::ReadOnly,
    Flag::Production,
    Flag::Ssh,
    Flag::Srv,
    Flag::InMemory,
    Flag::SeesSecrets,
    Flag::PathStyle,
    Flag::Https,
];

/// A choice among a few.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pick {
    Ssl,
    Tls,
    Google,
    KafkaAuth,
    OracleBy,
    Certificate,
    Agents,
    Provider,
    InfluxVersion,
}

/// One line of the form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    Text {
        which: Text,
        label: String,
        hint: String,
    },
    /// Typed, kept in memory, handed to the keychain on Save.
    Secret {
        kind: SecretKind,
        label: String,
    },
    Flag {
        which: Flag,
        label: String,
        note: Option<String>,
    },
    /// The options as (raw value, title).
    Pick {
        which: Pick,
        label: String,
        options: Vec<(String, String)>,
    },
    Note(String),
}

fn text(which: Text, label: &str) -> Row {
    Row::Text { which, label: label.into(), hint: String::new() }
}

fn hinted(which: Text, label: &str, hint: &str) -> Row {
    Row::Text { which, label: label.into(), hint: hint.into() }
}

fn flag(which: Flag, label: &str) -> Row {
    Row::Flag { which, label: label.into(), note: None }
}

fn pick(which: Pick, label: &str, options: &[(&str, &str)]) -> Row {
    let options = options.iter().map(|(raw, title)| ((*raw).into(), (*title).into())).collect();
    Row::Pick { which, label: label.into(), options }
}

/// The secret's words, as Swift's: "(saved — empty keeps it)" where one is.
fn secret(kind: SecretKind, label: &str, saved: bool) -> Row {
    let label = if saved { format!("{label} (saved — empty keeps it)") } else { label.into() };
    Row::Secret { kind, label }
}

/// What the keychain holds for the connection now, for the words.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Saved {
    pub password: bool,
    pub ssh: bool,
    pub service_account: bool,
    pub registry: bool,
}

/// The kinds' order in the form's list.
pub fn kinds() -> &'static [Kind] {
    &Kind::ALL
}

const SSL: &[(&str, &str)] = &[
    ("disable", "Disable"),
    ("prefer", "Prefer"),
    ("require", "Require"),
    ("verify-full", "Verify Full"),
];

const HTTP_TLS: &[(&str, &str)] = &[
    ("disable", "Off — http"),
    ("require", "On — don't check the certificate"),
    ("verify-full", "On — verify the certificate"),
];

/// The SASL mechanisms Kafka signs in with.
pub const KAFKA_MECHANISMS: [&str; 5] =
    ["PLAIN", "SCRAM-SHA-256", "SCRAM-SHA-512", "OAUTHBEARER", "GSSAPI"];

/// Oracle's SID, in `location`: else a service name.
pub const ORACLE_SID: &str = "sid";

/// DuckDB's in-memory file.
pub const DUCKDB_MEMORY: &str = ":memory:";

fn ssh_rows(saved: &Saved, rows: &mut Vec<Row>, connection: &Connection) {
    rows.push(flag(Flag::Ssh, "Through an SSH tunnel"));
    if connection.ssh_enabled {
        rows.push(text(Text::SshHost, "SSH host (a name from ~/.ssh/config works)"));
        rows.push(text(Text::SshPort, "SSH port"));
        rows.push(text(Text::SshUser, "SSH user (optional)"));
        rows.push(text(Text::SshKey, "Private key (optional — else ~/.ssh and your agent)"));
        let label = if saved.ssh {
            "SSH password or key passphrase"
        } else {
            "SSH password or key passphrase (optional)"
        };
        rows.push(secret(SecretKind::Ssh, label, saved.ssh));
    }
}

fn server(rows: &mut Vec<Row>, connection: &Connection, saved: &Saved) {
    rows.push(text(Text::Host, "Host"));
    rows.push(text(Text::Port, "Port"));
    rows.push(text(Text::User, "User"));
    rows.push(secret(SecretKind::Password, "Password", saved.password));
    let database =
        if connection.kind == Kind::Clickhouse { "Database (default)" } else { "Database" };
    rows.push(text(Text::Database, database));
    rows.push(pick(Pick::Ssl, "SSL", SSL));
    if connection.ssl_mode == SslMode::VerifyFull {
        rows.push(text(Text::CaFile, "CA bundle (optional — else the system's)"));
    }
    ssh_rows(saved, rows, connection);
}

fn http_kind(rows: &mut Vec<Row>, connection: &Connection, saved: &Saved) {
    let password = |label: &str| secret(SecretKind::Password, label, saved.password);
    match connection.kind {
        Kind::Dynamodb => {
            rows.push(hinted(Text::Location, "Region", "us-east-1"));
            rows.push(text(Text::Host, "Host (empty: AWS's own endpoint)"));
            rows.push(text(Text::Port, "Port"));
            rows.push(text(Text::AwsProfile, "AWS profile (empty: an access key)"));
            if connection.aws_profile.is_empty() {
                rows.push(text(Text::User, "Access key ID"));
                rows.push(password("Secret access key"));
            }
        }
        Kind::Influxdb => {
            rows.push(text(Text::Host, "Host"));
            rows.push(text(Text::Port, "Port"));
            rows.push(pick(
                Pick::InfluxVersion,
                "Version",
                &[("", "Ask the server (/ping)"), ("1", "1.x"), ("2", "2.x"), ("3", "3.x")],
            ));
            rows.push(text(Text::User, "User (1.x only)"));
            rows.push(password("Password, or a token"));
            rows.push(text(Text::Project, "Organization (2.x)"));
            rows.push(text(Text::Database, "Database or bucket"));
        }
        Kind::Rabbitmq => {
            rows.push(text(Text::Host, "Host"));
            rows.push(text(Text::Port, "Port"));
            rows.push(hinted(Text::User, "User", "guest"));
            rows.push(password("Password"));
            rows.push(hinted(Text::Database, "Vhost", "/"));
            rows.push(hinted(Text::BasePath, "Path (behind a proxy)", "/rabbitmq"));
        }
        Kind::Neo4j => {
            rows.push(text(Text::Host, "Host"));
            rows.push(text(Text::Port, "Port"));
            rows.push(hinted(Text::User, "User", "neo4j"));
            rows.push(password("Password"));
            rows.push(hinted(Text::Database, "Database", "neo4j"));
        }
        _ => {
            rows.push(text(Text::Host, "Host"));
            rows.push(text(Text::Port, "Port"));
            rows.push(text(Text::User, "User (optional — Basic auth)"));
            rows.push(password("Password (optional)"));
            rows.push(text(Text::BasePath, "Path (behind a proxy)"));
        }
    }
    rows.push(pick(Pick::Tls, "TLS", HTTP_TLS));
    let on_aws = connection.kind == Kind::Dynamodb && connection.host.trim().is_empty();
    if !on_aws {
        ssh_rows(saved, rows, connection);
    }
}

/// The rows for the connection's kind, as it is now: a switch that is on
/// shows what it asks for.
pub fn rows(connection: &Connection, saved: &Saved) -> Vec<Row> {
    let mut rows = vec![text(Text::Name, "Name")];
    let password = |label: &str| secret(SecretKind::Password, label, saved.password);
    match connection.kind {
        Kind::Sqlite | Kind::Duckdb => {
            let in_memory = connection.kind == Kind::Duckdb && is_in_memory(&connection.file_path);
            if connection.kind == Kind::Duckdb {
                rows.push(flag(Flag::InMemory, "In memory — nothing is kept when it closes"));
            }
            if !in_memory {
                rows.push(text(Text::File, "File"));
                if connection.kind == Kind::Duckdb {
                    rows.push(Row::Note(
                        "A file that isn't there yet is made — unless the connection is read-only."
                            .into(),
                    ));
                }
            }
        }
        Kind::Bigquery | Kind::Gcs => {
            rows.push(text(Text::Project, "Project"));
            if connection.kind == Kind::Bigquery {
                rows.push(text(Text::Database, "Default dataset (optional)"));
                rows.push(text(Text::Location, "Location (optional — US, EU, europe-west1…)"));
            }
            rows.push(pick(
                Pick::Google,
                "Sign in with",
                &[("serviceAccount", "Service account"), ("gcloud", "gcloud on this Mac")],
            ));
            if connection.big_query_auth == BigQueryAuth::ServiceAccount {
                let label = "Service account key (its JSON)";
                rows.push(secret(SecretKind::ServiceAccount, label, saved.service_account));
            }
        }
        Kind::S3 => {
            let providers: Vec<(&str, &str)> =
                StorageProvider::ALL.iter().map(|it| (it.raw(), provider_title(*it))).collect();
            rows.push(pick(Pick::Provider, "Provider", &providers));
            rows.push(text(Text::Location, "Region"));
            rows.push(text(Text::Host, "Endpoint"));
            rows.push(text(Text::Port, "Port (optional)"));
            rows.push(flag(Flag::Https, "HTTPS"));
            rows.push(flag(
                Flag::PathStyle,
                "Bucket name in the path (path-style — MinIO and most self-hosted)",
            ));
            rows.push(text(Text::AwsProfile, "AWS profile (empty: an access key)"));
            if connection.aws_profile.is_empty() {
                rows.push(text(Text::User, "Access key ID"));
                rows.push(password("Secret access key"));
            }
            rows.push(text(Text::Database, "Bucket (optional — when the key may list only it)"));
        }
        Kind::Redis => {
            rows.push(text(Text::Host, "Host"));
            rows.push(text(Text::Port, "Port"));
            rows.push(text(Text::User, "Username (ACL — optional)"));
            let label = if saved.password { "Password" } else { "Password (optional)" };
            rows.push(password(label));
            rows.push(hinted(Text::Database, "Database", "0"));
            rows.push(pick(Pick::Tls, "TLS", &[("disable", "Off"), ("require", "On (rediss)")]));
            ssh_rows(saved, &mut rows, connection);
        }
        Kind::Mongodb | Kind::Documentdb => {
            rows.push(flag(Flag::Srv, "SRV name — its hosts from DNS (mongodb+srv://)"));
            let host =
                if connection.srv { "SRV name" } else { "Host (a replica set's: a,b:27018,c)" };
            rows.push(text(Text::Host, host));
            if !connection.srv {
                rows.push(text(Text::Port, "Port"));
            }
            rows.push(text(Text::User, "User (optional)"));
            rows.push(password("Password"));
            rows.push(hinted(Text::Database, "Database", "test"));
            rows.push(hinted(
                Text::AuthSource,
                "Auth database",
                "admin — where the user is defined",
            ));
            rows.push(pick(Pick::Tls, "TLS", HTTP_TLS));
            if connection.ssl_mode == SslMode::VerifyFull {
                rows.push(text(Text::CaFile, "CA bundle (optional — else the system's)"));
            }
            ssh_rows(saved, &mut rows, connection);
        }
        Kind::Prometheus | Kind::Loki | Kind::Tempo => {
            rows.push(text(Text::Host, "Host"));
            rows.push(text(Text::Port, "Port"));
            rows.push(text(Text::BasePath, "Path"));
            rows.push(text(Text::User, "User (optional — Basic auth)"));
            rows.push(password("Password (optional)"));
            rows.push(hinted(
                Text::Database,
                "Tenant",
                "X-Scope-OrgID — optional, for multi-tenant servers",
            ));
            rows.push(pick(Pick::Tls, "TLS", HTTP_TLS));
            ssh_rows(saved, &mut rows, connection);
        }
        Kind::Elasticsearch | Kind::Opensearch => {
            rows.push(text(Text::Host, "Host"));
            rows.push(text(Text::Port, "Port"));
            rows.push(text(Text::BasePath, "Path"));
            rows.push(text(Text::AwsProfile, "AWS profile (empty: Basic auth)"));
            if connection.aws_profile.is_empty() {
                rows.push(text(Text::User, "User (optional — Basic auth)"));
                rows.push(password("Password (optional)"));
            } else {
                rows.push(text(Text::Location, "Region"));
            }
            rows.push(pick(Pick::Tls, "TLS", HTTP_TLS));
            ssh_rows(saved, &mut rows, connection);
        }
        Kind::Oracle => {
            rows.push(text(Text::Host, "Host"));
            rows.push(text(Text::Port, "Port"));
            rows.push(text(Text::User, "User"));
            rows.push(password("Password"));
            rows.push(pick(
                Pick::OracleBy,
                "Connect by",
                &[("", "Service name"), (ORACLE_SID, "SID")],
            ));
            let (label, hint) = if connection.location == ORACLE_SID {
                ("SID", "ORCL, XE")
            } else {
                ("Service name", "FREEPDB1, XEPDB1, ORCLPDB1…")
            };
            rows.push(hinted(Text::Database, label, hint));
            rows.push(pick(
                Pick::Tls,
                "TLS",
                &[
                    ("disable", "Off — TCP"),
                    ("require", "On (TCPS) — don't check the certificate"),
                    ("verify-full", "On (TCPS) — verify the certificate"),
                ],
            ));
            ssh_rows(saved, &mut rows, connection);
        }
        Kind::Kafka => kafka(&mut rows, connection, saved),
        Kind::Dynamodb
        | Kind::Influxdb
        | Kind::Neo4j
        | Kind::Rabbitmq
        | Kind::KafkaConnect
        | Kind::Ksqldb => http_kind(&mut rows, connection, saved),
        _ => server(&mut rows, connection, saved),
    }
    rows.push(flag(Flag::ReadOnly, "Read-only — refuse anything that writes"));
    rows.push(hinted(Text::Group, "Group", "none — the panel lists it under this name"));
    rows.push(Row::Flag {
        which: Flag::Production,
        label: "Production".into(),
        note: Some(
            "Labelled production, listed under Production, and asked with its name typed before \
             what destroys. Only this makes it so: its name and host aren't read for it."
                .into(),
        ),
    });
    let standard = if connection.is_production { "ask every time" } else { "read" };
    let agents: Vec<(String, String)> =
        std::iter::once((String::new(), format!("As its class — {standard}")))
            .chain(
                AgentAccess::ALL
                    .iter()
                    .map(|it| (it.raw().to_owned(), access_title(*it).to_owned())),
            )
            .collect();
    rows.push(Row::Pick { which: Pick::Agents, label: "Agents".into(), options: agents });
    let access = connection.agent_access.unwrap_or(if connection.is_production {
        AgentAccess::Ask
    } else {
        AgentAccess::Read
    });
    if matches!(access, AgentAccess::Read | AgentAccess::Ask) {
        rows.push(Row::Flag {
            which: Flag::SeesSecrets,
            label: "Agents see columns named like secrets".into(),
            note: Some(
                "Off, a column named like password, token or secret is masked in an agent's rows \
                 — a guess by name: a column under another name isn't."
                    .into(),
            ),
        });
    }
    rows
}

fn kafka(rows: &mut Vec<Row>, connection: &Connection, saved: &Saved) {
    rows.push(text(Text::Host, "Bootstrap servers (several: a:9092,b:9092)"));
    rows.push(text(Text::Port, "Port"));
    let mechanisms: Vec<(String, String)> = std::iter::once((String::new(), "No SASL".to_owned()))
        .chain(KAFKA_MECHANISMS.iter().map(|it| ((*it).to_owned(), format!("SASL {it}"))))
        .collect();
    rows.push(Row::Pick { which: Pick::KafkaAuth, label: "Sign in".into(), options: mechanisms });
    let password = |label: &str| secret(SecretKind::Password, label, saved.password);
    match connection.auth_source.trim().to_uppercase().as_str() {
        "" => {}
        "OAUTHBEARER" => {
            rows.push(hinted(
                Text::TokenUrl,
                "Token URL",
                "https://login.example.com/oauth2/token",
            ));
            rows.push(text(Text::User, "Client ID"));
            rows.push(password("Client secret"));
            rows.push(text(Text::Scope, "Scope (optional)"));
        }
        "GSSAPI" => {
            rows.push(hinted(
                Text::User,
                "Principal (optional — else kinit's default)",
                "me@EXAMPLE.COM",
            ));
            rows.push(text(Text::KerberosService, "Service name (optional — else kafka)"));
        }
        _ => {
            rows.push(text(Text::User, "User"));
            rows.push(password("Password"));
        }
    }
    rows.push(pick(Pick::Tls, "TLS", HTTP_TLS));
    if connection.ssl_mode == SslMode::VerifyFull {
        rows.push(text(Text::CaFile, "CA bundle (optional — else the system's)"));
    }
    if connection.ssl_mode != SslMode::Disable {
        rows.push(pick(
            Pick::Certificate,
            "Client certificate",
            &[
                ("none", "None"),
                ("pem", "PEM certificate and key"),
                ("pkcs12", "PKCS#12 bundle (.p12)"),
            ],
        ));
        match connection.client_certificate {
            ClientCertificate::None => {}
            ClientCertificate::Pem => {
                rows.push(text(Text::CertificateFile, "Certificate (PEM)"));
                rows.push(Row::Secret {
                    kind: SecretKind::ClientKey,
                    label: "Private key (PEM)".into(),
                });
                rows.push(Row::Secret {
                    kind: SecretKind::ClientPassphrase,
                    label: "Key passphrase (optional)".into(),
                });
            }
            ClientCertificate::Pkcs12 => {
                rows.push(Row::Secret {
                    kind: SecretKind::ClientKey,
                    label: "Bundle (.p12, base64)".into(),
                });
                rows.push(Row::Secret {
                    kind: SecretKind::ClientPassphrase,
                    label: "Bundle password (optional)".into(),
                });
            }
        }
    }
    let mut ssh = Vec::new();
    ssh_rows(saved, &mut ssh, connection);
    if let Some(Row::Flag { label, .. }) = ssh.first_mut() {
        *label = "Through an SSH tunnel (one broker)".into();
    }
    rows.extend(ssh);
    rows.push(hinted(
        Text::Registry,
        "Schema Registry (optional)",
        "https://registry.example.com:8081",
    ));
    if !connection.schema_registry.trim().is_empty() {
        rows.push(text(Text::RegistryUser, "Registry user (optional — API key)"));
        let label = "Registry password (API secret)";
        rows.push(secret(SecretKind::Registry, label, saved.registry));
    }
}

fn provider_title(provider: StorageProvider) -> &'static str {
    match provider {
        StorageProvider::Aws => "Amazon S3",
        StorageProvider::Digitalocean => "DigitalOcean Spaces",
        StorageProvider::Minio => "MinIO",
        StorageProvider::R2 => "Cloudflare R2",
        StorageProvider::Backblaze => "Backblaze B2",
        StorageProvider::Wasabi => "Wasabi",
        StorageProvider::Gcs => "Google Cloud Storage (HMAC)",
        StorageProvider::Custom => "Another (S3-compatible)",
    }
}

/// `DatabaseAgentAccess.title`.
pub fn access_title(access: AgentAccess) -> &'static str {
    match access {
        AgentAccess::Off => "Off",
        AgentAccess::Schema => "Schema only",
        AgentAccess::Read => "Read",
        AgentAccess::Ask => "Ask every time",
    }
}

pub fn is_in_memory(file: &str) -> bool {
    file == DUCKDB_MEMORY
}

fn number(value: Option<i64>) -> String {
    value.map(|it| it.to_string()).unwrap_or_default()
}

/// Digits only, as Swift's `Int($0.filter(\.isNumber))`.
fn digits(typed: &str) -> Option<i64> {
    let digits: String = typed.chars().filter(char::is_ascii_digit).collect();
    digits.parse().ok()
}

pub fn get(connection: &Connection, which: Text) -> String {
    match which {
        Text::Name => connection.name.clone(),
        Text::Host => connection.host.clone(),
        Text::Port => number(connection.port),
        Text::User => connection.user.clone(),
        Text::Database => connection.database.clone(),
        Text::File => connection.file_path.clone(),
        Text::Project => connection.project.clone(),
        Text::Location => connection.location.clone(),
        Text::BasePath => connection.base_path.clone(),
        Text::AuthSource => connection.auth_source.clone(),
        Text::CaFile => connection.ca_file.clone(),
        Text::Group => connection.group.clone(),
        Text::SshHost => connection.ssh_host.clone(),
        Text::SshPort => number(connection.ssh_port),
        Text::SshUser => connection.ssh_user.clone(),
        Text::SshKey => connection.ssh_key_file.clone(),
        Text::Registry => connection.schema_registry.clone(),
        Text::RegistryUser => connection.registry_user.clone(),
        Text::TokenUrl => connection.token_url.clone(),
        Text::Scope => connection.oauth_scope.clone(),
        Text::KerberosService => connection.kerberos_service.clone(),
        Text::CertificateFile => connection.client_certificate_file.clone(),
        Text::AwsProfile => connection.aws_profile.clone(),
    }
}

pub fn set(connection: &mut Connection, which: Text, value: &str) {
    let value = value.to_owned();
    match which {
        Text::Name => connection.name = value,
        Text::Host => connection.host = value,
        Text::Port => connection.port = digits(&value),
        Text::User => connection.user = value,
        Text::Database => connection.database = value,
        Text::File => connection.file_path = value,
        Text::Project => connection.project = value,
        Text::Location => {
            if connection.kind == Kind::S3
                && matches!(
                    connection.provider,
                    StorageProvider::Aws
                        | StorageProvider::Digitalocean
                        | StorageProvider::Backblaze
                        | StorageProvider::Wasabi
                )
            {
                connection.host = connection.provider.endpoint(&value);
            }
            connection.location = value;
        }
        Text::BasePath => connection.base_path = value,
        Text::AuthSource => connection.auth_source = value,
        Text::CaFile => connection.ca_file = value,
        Text::Group => connection.group = value,
        Text::SshHost => connection.ssh_host = value,
        Text::SshPort => connection.ssh_port = digits(&value),
        Text::SshUser => connection.ssh_user = value,
        Text::SshKey => connection.ssh_key_file = value,
        Text::Registry => connection.schema_registry = value,
        Text::RegistryUser => connection.registry_user = value,
        Text::TokenUrl => connection.token_url = value,
        Text::Scope => connection.oauth_scope = value,
        Text::KerberosService => connection.kerberos_service = value,
        Text::CertificateFile => connection.client_certificate_file = value,
        Text::AwsProfile => connection.aws_profile = value,
    }
}

pub fn is_on(connection: &Connection, which: Flag) -> bool {
    match which {
        Flag::ReadOnly => connection.read_only,
        Flag::Production => connection.is_production,
        Flag::Ssh => connection.ssh_enabled,
        Flag::Srv => connection.srv,
        Flag::InMemory => is_in_memory(&connection.file_path),
        Flag::SeesSecrets => connection.agent_sees_secrets,
        Flag::PathStyle => connection.path_style,
        Flag::Https => connection.ssl_mode != SslMode::Disable,
    }
}

pub fn turn(connection: &mut Connection, which: Flag, on: bool) {
    match which {
        Flag::ReadOnly => connection.read_only = on,
        Flag::Production => connection.is_production = on,
        Flag::Ssh => connection.ssh_enabled = on,
        Flag::Srv => connection.srv = on,
        Flag::InMemory => {
            connection.file_path = if on { DUCKDB_MEMORY.into() } else { String::new() };
        }
        Flag::SeesSecrets => connection.agent_sees_secrets = on,
        Flag::PathStyle => connection.path_style = on,
        Flag::Https => {
            connection.ssl_mode = if on { SslMode::Require } else { SslMode::Disable };
        }
    }
}

pub fn chosen(connection: &Connection, which: Pick) -> String {
    match which {
        Pick::Ssl | Pick::Tls => connection.ssl_mode.raw().into(),
        Pick::Google => connection.big_query_auth.raw().into(),
        Pick::KafkaAuth => connection.auth_source.trim().to_uppercase(),
        Pick::OracleBy | Pick::InfluxVersion => connection.location.clone(),
        Pick::Certificate => connection.client_certificate.raw().into(),
        Pick::Agents => connection.agent_access.map(|it| it.raw().to_owned()).unwrap_or_default(),
        Pick::Provider => connection.provider.raw().into(),
    }
}

pub fn choose(connection: &mut Connection, which: Pick, raw: &str) {
    match which {
        Pick::Ssl | Pick::Tls => {
            if let Some(mode) = SslMode::from_raw(raw) {
                connection.ssl_mode = mode;
            }
        }
        Pick::Google => {
            if let Some(auth) = BigQueryAuth::from_raw(raw) {
                connection.big_query_auth = auth;
            }
        }
        Pick::KafkaAuth => connection.auth_source = raw.into(),
        Pick::OracleBy | Pick::InfluxVersion => connection.location = raw.into(),
        Pick::Certificate => {
            if let Some(certificate) = ClientCertificate::from_raw(raw) {
                connection.client_certificate = certificate;
            }
        }
        Pick::Agents => connection.agent_access = AgentAccess::from_raw(raw),
        Pick::Provider => {
            if let Some(provider) = StorageProvider::from_raw(raw) {
                connection.apply(provider);
            }
        }
    }
}

/// Another kind picked: its port, and the TLS it starts with (Swift's
/// `onChange(of: connection.kind)`).
pub fn change_kind(connection: &mut Connection, kind: Kind) {
    connection.kind = kind;
    connection.port = kind.default_port().map(i64::from);
    let plain = kind == Kind::Redis
        || kind.is_observability()
        || kind.is_search()
        || kind == Kind::Mongodb
        || matches!(
            kind,
            Kind::Dynamodb
                | Kind::Influxdb
                | Kind::Neo4j
                | Kind::Rabbitmq
                | Kind::Kafka
                | Kind::KafkaConnect
                | Kind::Ksqldb
                | Kind::Oracle
                | Kind::Duckdb
        );
    if plain && connection.ssl_mode == SslMode::Prefer {
        connection.ssl_mode = SslMode::Disable;
    }
    if kind == Kind::Documentdb {
        connection.ssl_mode = SslMode::VerifyFull;
    }
    if kind == Kind::S3 {
        let provider = connection.provider;
        connection.apply(provider);
    }
    if kind == Kind::Gcs {
        connection.big_query_auth = BigQueryAuth::Gcloud;
    }
}

/// Why it can't be saved or tested yet (Swift's `DatabaseConnection.problem`).
pub fn problem(connection: &Connection) -> Option<String> {
    let blank = |text: &str| text.trim().is_empty();
    if blank(&connection.name) {
        return Some("A name, please.".into());
    }
    let said = |words: &str| Some(words.to_owned());
    match connection.kind {
        Kind::Sqlite => connection.file_path.is_empty().then(|| "Choose the database file.".into()),
        Kind::Duckdb => connection
            .file_path
            .is_empty()
            .then(|| "Choose the database file, or keep it in memory.".into()),
        Kind::Bigquery | Kind::Gcs => {
            connection.project.is_empty().then(|| "The project, please.".into())
        }
        Kind::S3 => {
            if blank(&connection.host) {
                return said("The endpoint, please.");
            }
            if connection.aws_profile.is_empty() && connection.user.is_empty() {
                return said("The access key, or an AWS profile.");
            }
            None
        }
        kind => {
            if blank(&connection.host) {
                return said("The host, please.");
            }
            if kind == Kind::Oracle && blank(&connection.database) {
                return said(if connection.location == ORACLE_SID {
                    "The SID, please."
                } else {
                    "The service name, please — FREEPDB1, XEPDB1, ORCLPDB1…"
                });
            }
            if kind == Kind::Redis
                && !connection.database.is_empty()
                && connection.database.parse::<i64>().map_or(true, |it| it < 0)
            {
                return said("The database is a number: 0, 1, 2…");
            }
            if connection.port.is_some_and(|it| !(1..=65535).contains(&it)) {
                return said("The port is 1 to 65535.");
            }
            if connection.ssh_enabled && blank(&connection.ssh_host) {
                return said("The SSH host, please.");
            }
            if connection.ssh_enabled && connection.port.is_none() && kind.default_port().is_none()
            {
                return said("The database's port, for the tunnel.");
            }
            if kind == Kind::Kafka
                && let Some(registry) =
                    overterm_database_kafka::schema::problem(&connection.schema_registry)
            {
                return Some(registry);
            }
            if kind == Kind::Kafka
                && let Some(auth) = kafka_auth_problem(connection)
            {
                return Some(auth);
            }
            if kind == Kind::Kafka && connection.ssh_enabled && connection.host.contains(',') {
                return said(
                    "Through a tunnel, one broker: its address — a cluster's other brokers can't \
                     be reached that way.",
                );
            }
            if kind.is_mongo()
                && connection.ssh_enabled
                && (connection.srv || connection.host.contains(','))
            {
                return said(
                    "Through a tunnel, one host: the cluster's endpoint or the primary — not an \
                     srv name or a list.",
                );
            }
            None
        }
    }
}

/// What Kafka's authentication lacks (Swift's `kafkaAuthProblem`).
fn kafka_auth_problem(connection: &Connection) -> Option<String> {
    if connection.client_certificate != ClientCertificate::None {
        if matches!(connection.ssl_mode, SslMode::Disable | SslMode::Prefer) {
            return Some("A client certificate is presented over TLS: turn TLS on.".into());
        }
        if connection.client_certificate == ClientCertificate::Pem
            && connection.client_certificate_file.trim().is_empty()
        {
            return Some("Choose the client certificate's PEM file.".into());
        }
    }
    match connection.auth_source.trim().to_uppercase().as_str() {
        "OAUTHBEARER" => {
            if connection.user.trim().is_empty() {
                return Some("OAUTHBEARER signs in with a client ID, please.".into());
            }
            overterm_database_kafka::oauth::problem(&connection.token_url)
        }
        "GSSAPI" => {
            let service = connection.kerberos_service.trim();
            let odd = service.contains('@') || service.contains('/');
            (odd || service.chars().any(char::is_whitespace)).then(|| {
                "The Kerberos service name is the principal's first part only — kafka, not \
                 kafka/host@REALM."
                    .into()
            })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(connection: &Connection) -> Vec<String> {
        rows(connection, &Saved::default())
            .into_iter()
            .filter_map(|row| match row {
                Row::Text { label, .. } | Row::Secret { label, .. } => Some(label),
                Row::Flag { label, .. } | Row::Pick { label, .. } => Some(label),
                Row::Note(_) => None,
            })
            .collect()
    }

    #[test]
    fn a_server_asks_for_its_address_and_a_tunnel_asks_for_more() {
        let mut connection = Connection::new("1", "Shop", Kind::Postgres);
        let asked = labels(&connection);
        assert_eq!(&asked[..6], ["Name", "Host", "Port", "User", "Password", "Database"]);
        assert!(!asked.iter().any(|it| it.starts_with("SSH host")));
        turn(&mut connection, Flag::Ssh, true);
        assert!(labels(&connection).iter().any(|it| it.starts_with("SSH host")));
        let saved = Saved { password: true, ..Saved::default() };
        let rows = rows(&connection, &saved);
        assert!(rows.contains(&Row::Secret {
            kind: SecretKind::Password,
            label: "Password (saved — empty keeps it)".into()
        }));
    }

    #[test]
    fn a_file_kind_asks_for_its_file() {
        let mut duck = Connection::new("1", "Duck", Kind::Duckdb);
        assert!(labels(&duck).contains(&"File".to_owned()));
        turn(&mut duck, Flag::InMemory, true);
        assert_eq!(duck.file_path, DUCKDB_MEMORY);
        assert!(!labels(&duck).contains(&"File".to_owned()));
        assert_eq!(problem(&duck), None);
    }

    #[test]
    fn what_is_missing_is_said() {
        let mut connection = Connection::new("1", " ", Kind::Postgres);
        assert_eq!(problem(&connection).as_deref(), Some("A name, please."));
        connection.name = "Shop".into();
        connection.host = " ".into();
        assert_eq!(problem(&connection).as_deref(), Some("The host, please."));
        connection.host = "db".into();
        connection.port = Some(70_000);
        assert_eq!(problem(&connection).as_deref(), Some("The port is 1 to 65535."));
        connection.port = Some(5432);
        connection.ssh_enabled = true;
        assert_eq!(problem(&connection).as_deref(), Some("The SSH host, please."));
        connection.ssh_host = "bastion".into();
        assert_eq!(problem(&connection), None);
        let mut redis = Connection::new("2", "Cache", Kind::Redis);
        redis.host = "localhost".into();
        redis.database = "x".into();
        assert_eq!(problem(&redis).as_deref(), Some("The database is a number: 0, 1, 2…"));
        let sqlite = Connection::new("3", "Local", Kind::Sqlite);
        assert_eq!(problem(&sqlite).as_deref(), Some("Choose the database file."));
    }

    #[test]
    fn another_kind_takes_its_port_and_tls() {
        let mut connection = Connection::new("1", "Shop", Kind::Postgres);
        change_kind(&mut connection, Kind::Redis);
        assert_eq!(connection.port, Some(6379));
        assert_eq!(connection.ssl_mode, SslMode::Disable);
        change_kind(&mut connection, Kind::Documentdb);
        assert_eq!(connection.ssl_mode, SslMode::VerifyFull);
        set(&mut connection, Text::Port, "27a017");
        assert_eq!(connection.port, Some(27017));
    }
}
