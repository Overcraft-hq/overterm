//! One saved connection, as `connections.json` holds it: read field by field,
//! so that a file written before a field existed still opens, and written as
//! the Swift app writes it. Its password, key or token is never a field: those
//! are in the system's secret store ([`crate::store`]).

use serde_json::{Map, Value};

use crate::origin::Origin;

/// The databases the client speaks — and the object stores it browses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Postgres,
    Mysql,
    Sqlite,
    Redshift,
    Clickhouse,
    Bigquery,
    Redis,
    Prometheus,
    Loki,
    Tempo,
    Mongodb,
    Documentdb,
    Mariadb,
    Elasticsearch,
    Opensearch,
    Dynamodb,
    Influxdb,
    Neo4j,
    Rabbitmq,
    Oracle,
    Duckdb,
    Kafka,
    KafkaConnect,
    Ksqldb,
    S3,
    Gcs,
}

impl Kind {
    pub const ALL: [Kind; 26] = [
        Kind::Postgres,
        Kind::Mysql,
        Kind::Sqlite,
        Kind::Redshift,
        Kind::Clickhouse,
        Kind::Bigquery,
        Kind::Redis,
        Kind::Prometheus,
        Kind::Loki,
        Kind::Tempo,
        Kind::Mongodb,
        Kind::Documentdb,
        Kind::Mariadb,
        Kind::Elasticsearch,
        Kind::Opensearch,
        Kind::Dynamodb,
        Kind::Influxdb,
        Kind::Neo4j,
        Kind::Rabbitmq,
        Kind::Oracle,
        Kind::Duckdb,
        Kind::Kafka,
        Kind::KafkaConnect,
        Kind::Ksqldb,
        Kind::S3,
        Kind::Gcs,
    ];

    /// As the file writes it.
    pub fn raw(self) -> &'static str {
        match self {
            Kind::Postgres => "postgres",
            Kind::Mysql => "mysql",
            Kind::Sqlite => "sqlite",
            Kind::Redshift => "redshift",
            Kind::Clickhouse => "clickhouse",
            Kind::Bigquery => "bigquery",
            Kind::Redis => "redis",
            Kind::Prometheus => "prometheus",
            Kind::Loki => "loki",
            Kind::Tempo => "tempo",
            Kind::Mongodb => "mongodb",
            Kind::Documentdb => "documentdb",
            Kind::Mariadb => "mariadb",
            Kind::Elasticsearch => "elasticsearch",
            Kind::Opensearch => "opensearch",
            Kind::Dynamodb => "dynamodb",
            Kind::Influxdb => "influxdb",
            Kind::Neo4j => "neo4j",
            Kind::Rabbitmq => "rabbitmq",
            Kind::Oracle => "oracle",
            Kind::Duckdb => "duckdb",
            Kind::Kafka => "kafka",
            Kind::KafkaConnect => "kafkaConnect",
            Kind::Ksqldb => "ksqldb",
            Kind::S3 => "s3",
            Kind::Gcs => "gcs",
        }
    }

    pub fn from_raw(raw: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|it| it.raw() == raw)
    }

    pub fn title(self) -> &'static str {
        match self {
            Kind::Postgres => "PostgreSQL",
            Kind::Mysql => "MySQL",
            Kind::Sqlite => "SQLite",
            Kind::Redshift => "Amazon Redshift",
            Kind::Clickhouse => "ClickHouse",
            Kind::Bigquery => "BigQuery",
            Kind::Redis => "Redis",
            Kind::Prometheus => "Prometheus",
            Kind::Loki => "Loki",
            Kind::Tempo => "Tempo",
            Kind::Mongodb => "MongoDB",
            Kind::Documentdb => "Amazon DocumentDB",
            Kind::Mariadb => "MariaDB",
            Kind::Elasticsearch => "Elasticsearch",
            Kind::Opensearch => "OpenSearch",
            Kind::Dynamodb => "Amazon DynamoDB",
            Kind::Influxdb => "InfluxDB",
            Kind::Neo4j => "Neo4j",
            Kind::Rabbitmq => "RabbitMQ",
            Kind::Oracle => "Oracle Database",
            Kind::Duckdb => "DuckDB",
            Kind::Kafka => "Apache Kafka",
            Kind::KafkaConnect => "Kafka Connect",
            Kind::Ksqldb => "ksqlDB",
            Kind::S3 => "S3-Compatible Storage",
            Kind::Gcs => "Google Cloud Storage",
        }
    }

    /// Its port when nobody says otherwise; `None` for those with no server.
    pub fn default_port(self) -> Option<u16> {
        Some(match self {
            Kind::Postgres => 5432,
            Kind::Mysql | Kind::Mariadb => 3306,
            Kind::Redshift => 5439,
            // ClickHouse's HTTP interface; 8443 with TLS.
            Kind::Clickhouse => 8123,
            Kind::Redis => 6379,
            Kind::Prometheus => 9090,
            Kind::Loki => 3100,
            Kind::Tempo => 3200,
            Kind::Mongodb | Kind::Documentdb => 27017,
            Kind::Elasticsearch | Kind::Opensearch => 9200,
            // DynamoDB Local's; AWS's own is a region's endpoint.
            Kind::Dynamodb => 8000,
            Kind::Influxdb => 8086,
            // The HTTP API's; Bolt is 7687.
            Kind::Neo4j => 7474,
            // The management API's; AMQP is 5672.
            Kind::Rabbitmq => 15672,
            Kind::Oracle => 1521,
            Kind::Kafka => 9092,
            Kind::KafkaConnect => 8083,
            Kind::Ksqldb => 8088,
            Kind::Sqlite | Kind::Duckdb | Kind::Bigquery | Kind::S3 | Kind::Gcs => return None,
        })
    }

    /// Files, not tables: its tree is buckets and folders, no console.
    pub fn is_storage(self) -> bool {
        matches!(self, Kind::S3 | Kind::Gcs)
    }

    /// A host, a port, a user and a password.
    pub fn uses_server(self) -> bool {
        !matches!(self, Kind::Sqlite | Kind::Duckdb | Kind::Bigquery | Kind::S3 | Kind::Gcs)
    }

    /// Prometheus, Loki, Tempo: queries over a window of time; they only read.
    pub fn is_observability(self) -> bool {
        matches!(self, Kind::Prometheus | Kind::Loki | Kind::Tempo)
    }

    /// Elasticsearch, OpenSearch: Kibana's Dev Tools requests.
    pub fn is_search(self) -> bool {
        matches!(self, Kind::Elasticsearch | Kind::Opensearch)
    }

    pub fn is_redis(self) -> bool {
        self == Kind::Redis
    }

    /// The mongo shell's statements: MongoDB, and DocumentDB.
    pub fn is_mongo(self) -> bool {
        matches!(self, Kind::Mongodb | Kind::Documentdb)
    }

    /// A file on this computer, not a server: SQLite's, DuckDB's.
    pub fn is_file(self) -> bool {
        matches!(self, Kind::Sqlite | Kind::Duckdb)
    }

    /// What the tree's first level holds, one of them, in the kind's word.
    pub fn schema_noun(self) -> &'static str {
        if self.is_redis() || self.is_mongo() || matches!(self, Kind::Influxdb | Kind::Neo4j) {
            return "database";
        }
        match self {
            Kind::Dynamodb => "region",
            Kind::Rabbitmq => "vhost",
            _ if self.is_observability()
                || self.is_search()
                || matches!(self, Kind::KafkaConnect | Kind::Ksqldb) =>
            {
                "folder"
            }
            _ => "schema",
        }
    }

    /// The schema a new connection starts on.
    pub fn default_schema(self) -> Option<&'static str> {
        match self {
            Kind::Postgres | Kind::Redshift => Some("public"),
            Kind::Duckdb => Some("main"),
            Kind::Kafka => Some("topics"),
            Kind::KafkaConnect => Some("connectors"),
            Kind::Ksqldb => Some("streams"),
            _ => None,
        }
    }
}

/// A choice the file keeps by its raw value.
macro_rules! choice {
    ($(#[$meta:meta])* $name:ident { $($case:ident = $raw:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum $name { $($case),+ }

        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$case),+];

            pub fn raw(self) -> &'static str {
                match self { $($name::$case => $raw),+ }
            }

            pub fn from_raw(raw: &str) -> Option<$name> {
                Self::ALL.iter().copied().find(|it| it.raw() == raw)
            }
        }
    };
}

choice!(
    /// TLS, as libpq names the choices.
    SslMode { Disable = "disable", Prefer = "prefer", Require = "require", VerifyFull = "verify-full" }
);
choice!(
    /// How BigQuery (and GCS) is signed in to.
    BigQueryAuth { ServiceAccount = "serviceAccount", Gcloud = "gcloud" }
);
choice!(
    /// Which client certificate a Kafka connection presents over TLS.
    ClientCertificate { None = "none", Pem = "pem", Pkcs12 = "pkcs12" }
);
choice!(
    /// What agents may do with a connection (DB-G3).
    AgentAccess { Off = "off", Schema = "schema", Read = "read", Ask = "ask" }
);
choice!(
    /// Whose S3 it is: the endpoint a region makes, and how buckets are named.
    StorageProvider {
        Aws = "aws", Digitalocean = "digitalocean", Minio = "minio", R2 = "r2", Backblaze = "backblaze", Wasabi = "wasabi", Gcs = "gcs",
        Custom = "custom"
    }
);

impl StorageProvider {
    pub fn default_region(self) -> &'static str {
        match self {
            StorageProvider::Digitalocean => "nyc3",
            StorageProvider::Backblaze => "us-west-004",
            StorageProvider::R2 | StorageProvider::Gcs => "auto",
            _ => "us-east-1",
        }
    }

    /// Its endpoint in a region; R2's needs the account's id in place of `ACCOUNT_ID`.
    pub fn endpoint(self, region: &str) -> String {
        match self {
            StorageProvider::Aws => format!("s3.{region}.amazonaws.com"),
            StorageProvider::Digitalocean => format!("{region}.digitaloceanspaces.com"),
            StorageProvider::Minio => "localhost".into(),
            StorageProvider::R2 => "ACCOUNT_ID.r2.cloudflarestorage.com".into(),
            StorageProvider::Backblaze => format!("s3.{region}.backblazeb2.com"),
            StorageProvider::Wasabi => format!("s3.{region}.wasabisys.com"),
            StorageProvider::Gcs => "storage.googleapis.com".into(),
            StorageProvider::Custom => String::new(),
        }
    }

    /// Bucket names in the path (`host/bucket/key`) rather than the host.
    pub fn path_style(self) -> bool {
        matches!(self, StorageProvider::Minio | StorageProvider::Custom | StorageProvider::R2)
    }
}

/// One saved connection.
#[derive(Clone, Debug, PartialEq)]
pub struct Connection {
    /// A UUID, as Swift writes one: in capitals.
    pub id: String,
    pub name: String,
    pub kind: Kind,
    pub host: String,
    pub port: Option<i64>,
    pub user: String,
    pub database: String,
    pub ssl_mode: SslMode,
    pub file_path: String,
    pub project: String,
    pub location: String,
    pub big_query_auth: BigQueryAuth,
    pub read_only: bool,
    /// Production, as the person marked it (DB-G2) — never guessed.
    pub is_production: bool,
    /// `None`: its class's default — production asks, any other reads.
    pub agent_access: Option<AgentAccess>,
    pub agent_sees_secrets: bool,
    pub group: String,
    pub provider: StorageProvider,
    pub path_style: bool,
    pub aws_profile: String,
    pub ssh_enabled: bool,
    pub ssh_host: String,
    pub ssh_port: Option<i64>,
    pub ssh_user: String,
    pub ssh_key_file: String,
    pub base_path: String,
    pub auth_source: String,
    pub ca_file: String,
    pub srv: bool,
    pub schema_registry: String,
    pub registry_user: String,
    pub client_certificate: ClientCertificate,
    pub client_certificate_file: String,
    pub token_url: String,
    pub oauth_scope: String,
    pub kerberos_service: String,
    /// Where it was made from: written back as the file has it.
    pub origin: Option<Origin>,
}

/// Why an entry of the file isn't a connection this version can read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unreadable(pub &'static str);

impl Connection {
    /// A new one of `kind`, as the form starts it.
    pub fn new(id: impl Into<String>, name: impl Into<String>, kind: Kind) -> Connection {
        let mut made = Connection {
            id: id.into(),
            name: name.into(),
            kind,
            host: "localhost".into(),
            port: kind.default_port().map(i64::from),
            user: String::new(),
            database: String::new(),
            ssl_mode: SslMode::Prefer,
            file_path: String::new(),
            project: String::new(),
            location: String::new(),
            big_query_auth: BigQueryAuth::ServiceAccount,
            read_only: false,
            is_production: false,
            agent_access: None,
            agent_sees_secrets: false,
            group: String::new(),
            provider: StorageProvider::Aws,
            path_style: false,
            aws_profile: String::new(),
            ssh_enabled: false,
            ssh_host: String::new(),
            ssh_port: Some(22),
            ssh_user: String::new(),
            ssh_key_file: String::new(),
            base_path: String::new(),
            auth_source: String::new(),
            ca_file: String::new(),
            srv: false,
            schema_registry: String::new(),
            registry_user: String::new(),
            client_certificate: ClientCertificate::None,
            client_certificate_file: String::new(),
            token_url: String::new(),
            oauth_scope: String::new(),
            kerberos_service: String::new(),
            origin: None,
        };
        if matches!(kind, Kind::Bigquery | Kind::Gcs) {
            made.big_query_auth = BigQueryAuth::Gcloud;
        }
        if kind == Kind::S3 {
            made.apply(StorageProvider::Aws);
        }
        // MongoDB doesn't negotiate TLS; DocumentDB's clusters have it on.
        if kind == Kind::Mongodb {
            made.ssl_mode = SslMode::Disable;
        }
        if kind == Kind::Documentdb {
            made.ssl_mode = SslMode::VerifyFull;
        }
        made
    }

    /// A provider's endpoint, region and addressing, as a starting point.
    pub fn apply(&mut self, provider: StorageProvider) {
        self.provider = provider;
        self.host = provider.endpoint(provider.default_region());
        self.location = provider.default_region().into();
        self.path_style = provider.path_style();
        self.port = (provider == StorageProvider::Minio).then_some(9000);
        self.ssl_mode =
            if provider == StorageProvider::Minio { SslMode::Disable } else { SslMode::Require };
    }

    pub fn uses_tunnel(&self) -> bool {
        self.ssh_enabled && self.kind.uses_server() && !self.ssh_host.is_empty()
    }

    /// The same kind at the same host and port, by the same way there.
    pub fn is_same_server(&self, other: &Connection) -> bool {
        let here = |host: &str| {
            let lower = host.to_lowercase();
            if ["localhost", "127.0.0.1", "::1"].contains(&lower.as_str()) {
                "localhost".to_string()
            } else {
                lower
            }
        };
        if self.kind != other.kind
            || self.port != other.port
            || here(&self.host) != here(&other.host)
            || self.uses_tunnel() != other.uses_tunnel()
        {
            return false;
        }
        !self.uses_tunnel()
            || (self.ssh_host.to_lowercase() == other.ssh_host.to_lowercase()
                && self.ssh_port.unwrap_or(22) == other.ssh_port.unwrap_or(22))
    }

    /// Whether it says it came from a place that isn't `other`.
    pub fn is_from_elsewhere(&self, other: Option<&Origin>) -> bool {
        let (Some(origin), Some(other)) = (&self.origin, other) else { return false };
        if origin.place().is_none() || other.place().is_none() {
            return false;
        }
        !origin.is_same(Some(other))
    }

    /// As the form leaves it: another host, port, kind or tunnel than the
    /// `original`'s is the person's own address, no longer its origin's.
    pub fn edited(&self, original: &Connection) -> Connection {
        let mut now = self.clone();
        if !self.is_same_server(original) {
            now.origin = None;
        }
        now
    }

    /// One entry of the file, read as Swift's decoder reads it: a field
    /// missing or null takes its default; one of the wrong type, or a choice
    /// this version doesn't know, makes the entry unreadable — but for the
    /// client certificate (none), agents' access (off: a choice was made) and
    /// the origin (kept as it is).
    pub fn read(entry: &Value) -> Result<Connection, Unreadable> {
        let object = entry.as_object().ok_or(Unreadable("not an object"))?;
        let field = |key: &str| object.get(key).filter(|it| !it.is_null());
        let text = |key: &'static str, default: &str| -> Result<String, Unreadable> {
            match field(key) {
                None => Ok(default.to_string()),
                Some(Value::String(it)) => Ok(it.clone()),
                Some(_) => Err(Unreadable(key)),
            }
        };
        let flag = |key: &'static str| -> Result<bool, Unreadable> {
            match field(key) {
                None => Ok(false),
                Some(Value::Bool(it)) => Ok(*it),
                Some(_) => Err(Unreadable(key)),
            }
        };
        let number = |key: &'static str| -> Result<Option<i64>, Unreadable> {
            match field(key) {
                None => Ok(None),
                Some(it) => whole(it).map(Some).ok_or(Unreadable(key)),
            }
        };
        fn choice<T>(
            value: Option<&Value>,
            key: &'static str,
            read: impl Fn(&str) -> Option<T>,
        ) -> Result<Option<T>, Unreadable> {
            match value {
                None => Ok(None),
                Some(Value::String(raw)) => read(raw).map(Some).ok_or(Unreadable(key)),
                Some(_) => Err(Unreadable(key)),
            }
        }
        let id = match object.get("id") {
            Some(Value::String(id)) if is_uuid(id) => id.to_uppercase(),
            _ => return Err(Unreadable("id")),
        };
        let name = match object.get("name") {
            Some(Value::String(name)) => name.clone(),
            _ => return Err(Unreadable("name")),
        };
        let kind = match object.get("kind") {
            Some(Value::String(raw)) => Kind::from_raw(raw).ok_or(Unreadable("kind"))?,
            _ => return Err(Unreadable("kind")),
        };
        Ok(Connection {
            id,
            name,
            kind,
            host: text("host", "localhost")?,
            port: number("port")?,
            user: text("user", "")?,
            database: text("database", "")?,
            ssl_mode: choice(field("sslMode"), "sslMode", SslMode::from_raw)?
                .unwrap_or(SslMode::Prefer),
            file_path: text("filePath", "")?,
            project: text("project", "")?,
            location: text("location", "")?,
            big_query_auth: choice(field("bigQueryAuth"), "bigQueryAuth", BigQueryAuth::from_raw)?
                .unwrap_or(BigQueryAuth::ServiceAccount),
            read_only: flag("readOnly")?,
            is_production: marked_production(object),
            agent_access: choice(field("agentAccess"), "agentAccess", AgentAccess::from_raw)
                .unwrap_or(Some(AgentAccess::Off)),
            agent_sees_secrets: flag("agentSeesSecrets")?,
            group: text("group", "")?,
            provider: choice(field("provider"), "provider", StorageProvider::from_raw)?
                .unwrap_or(StorageProvider::Aws),
            path_style: flag("pathStyle")?,
            aws_profile: text("awsProfile", "")?,
            ssh_enabled: flag("sshEnabled")?,
            ssh_host: text("sshHost", "")?,
            ssh_port: Some(number("sshPort")?.unwrap_or(22)),
            ssh_user: text("sshUser", "")?,
            ssh_key_file: text("sshKeyFile", "")?,
            base_path: text("basePath", "")?,
            auth_source: text("authSource", "")?,
            ca_file: text("caFile", "")?,
            srv: flag("srv")?,
            schema_registry: text("schemaRegistry", "")?,
            registry_user: text("registryUser", "")?,
            client_certificate: choice(
                field("clientCertificate"),
                "clientCertificate",
                ClientCertificate::from_raw,
            )
            .ok()
            .flatten()
            .unwrap_or(ClientCertificate::None),
            client_certificate_file: text("clientCertificateFile", "")?,
            token_url: text("tokenURL", "")?,
            oauth_scope: text("oauthScope", "")?,
            kerberos_service: text("kerberosService", "")?,
            origin: field("origin").map(Origin::read),
        })
    }

    /// As the file holds it: every field but those that are none.
    pub fn written(&self) -> Value {
        let mut object = Map::new();
        let mut put = |key: &str, value: Value| {
            object.insert(key.to_string(), value);
        };
        put("id", Value::from(self.id.clone()));
        put("name", Value::from(self.name.clone()));
        put("kind", Value::from(self.kind.raw()));
        put("host", Value::from(self.host.clone()));
        if let Some(port) = self.port {
            put("port", Value::from(port));
        }
        put("user", Value::from(self.user.clone()));
        put("database", Value::from(self.database.clone()));
        put("sslMode", Value::from(self.ssl_mode.raw()));
        put("filePath", Value::from(self.file_path.clone()));
        put("project", Value::from(self.project.clone()));
        put("location", Value::from(self.location.clone()));
        put("bigQueryAuth", Value::from(self.big_query_auth.raw()));
        put("readOnly", Value::from(self.read_only));
        put("production", Value::from(self.is_production));
        if let Some(access) = self.agent_access {
            put("agentAccess", Value::from(access.raw()));
        }
        put("agentSeesSecrets", Value::from(self.agent_sees_secrets));
        put("group", Value::from(self.group.clone()));
        put("provider", Value::from(self.provider.raw()));
        put("pathStyle", Value::from(self.path_style));
        put("awsProfile", Value::from(self.aws_profile.clone()));
        put("sshEnabled", Value::from(self.ssh_enabled));
        put("sshHost", Value::from(self.ssh_host.clone()));
        if let Some(port) = self.ssh_port {
            put("sshPort", Value::from(port));
        }
        put("sshUser", Value::from(self.ssh_user.clone()));
        put("sshKeyFile", Value::from(self.ssh_key_file.clone()));
        put("basePath", Value::from(self.base_path.clone()));
        put("authSource", Value::from(self.auth_source.clone()));
        put("caFile", Value::from(self.ca_file.clone()));
        put("srv", Value::from(self.srv));
        put("schemaRegistry", Value::from(self.schema_registry.clone()));
        put("registryUser", Value::from(self.registry_user.clone()));
        put("clientCertificate", Value::from(self.client_certificate.raw()));
        put("clientCertificateFile", Value::from(self.client_certificate_file.clone()));
        put("tokenURL", Value::from(self.token_url.clone()));
        put("oauthScope", Value::from(self.oauth_scope.clone()));
        put("kerberosService", Value::from(self.kerberos_service.clone()));
        if let Some(origin) = &self.origin {
            put("origin", origin.written().clone());
        }
        Value::Object(object)
    }
}

/// A number Swift's decoder takes for an `Int`: whole, and in range.
pub(crate) fn whole(value: &Value) -> Option<i64> {
    let number = value.as_number()?;
    number.as_i64().or_else(|| {
        number.as_f64().filter(|it| it.fract() == 0.0 && it.abs() < 9.2e18).map(|it| it as i64)
    })
}

/// A UUID as Foundation reads one: 8-4-4-4-12 hexadecimal digits, either case.
fn is_uuid(text: &str) -> bool {
    let parts: Vec<&str> = text.split('-').collect();
    parts.len() == 5
        && parts.iter().zip([8, 4, 4, 4, 12]).all(|(part, length)| {
            part.len() == length && part.bytes().all(|b| b.is_ascii_hexdigit())
        })
}

/// Whether the file says it was marked production by hand. Versions up to
/// 2.0.1 wrote a class too, and it wins where it is there: only `production`
/// is one now.
fn marked_production(object: &Map<String, Value>) -> bool {
    if let Some(Value::String(written)) = object.get("productionClass")
        && ["production", "notProduction", "automatic"].contains(&written.as_str())
    {
        return written == "production";
    }
    object.get("production") == Some(&Value::Bool(true))
}
