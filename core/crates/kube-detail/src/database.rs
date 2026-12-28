//! A database pod, as `d` sees it: which of its containers is a database the Database client
//! speaks (the same table as Docker's own client), the port a forward goes to, and where the
//! image's user, database and password come from — and the connection made of it.
//!
//! - **A Secret is read only on the person's ask**, never in the background: [`Target::wants`]
//!   names the Secrets and keys a GET would read, which the person is asked about first.
//! - **Of what was read, only the keys named are kept** ([`take`]), in memory, and handed to the
//!   connection form; a password goes nowhere else (the form keeps it in the keychain if it is
//!   saved). [`Read`] never prints a value.
//! - **A password written in the spec is never taken**: it is left for the person to type.
//!
//! Pure: who reads the pod, the Secrets and the forward is elsewhere.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use overterm_database::connection::{Connection, Kind as DatabaseKind, SslMode};
use overterm_database::guess::{Guess, UNSAVED_ID};
use overterm_database::image::{ClientKind, kind_of_image};
use overterm_database::image_env::ImageEnv;
use overterm_database::origin::{Origin, Place, Pod, PodOwner};
use serde_json::{Map, Value};

use crate::object::whole;

/// The kinds the Database client speaks, as the page says them.
pub const SPOKEN: &str = "PostgreSQL, MySQL, MariaDB, ClickHouse, Redis, Valkey and MongoDB";

/// Where a forward goes when nothing says otherwise.
pub const LOOPBACK: &str = "127.0.0.1";

/// What a value of a container's env is, as its spec says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Literal(String),
    /// A Secret's key, which is read only when the person asks.
    Secret {
        name: String,
        key: String,
    },
    /// A key an `envFrom` Secret gives only if it holds it, which isn't known without reading
    /// it: read and not there, the next name the image reads is tried.
    SecretIfHeld {
        name: String,
        key: String,
    },
    /// A ConfigMap's key, a field of the pod: not read.
    Elsewhere,
}

impl Source {
    pub fn secret(&self) -> Option<&str> {
        match self {
            Source::Secret { name, .. } | Source::SecretIfHeld { name, .. } => Some(name),
            Source::Literal(_) | Source::Elsewhere => None,
        }
    }
}

/// What a Secret is asked for: the keys the env names from it, and those an `envFrom` takes
/// from it only if it holds them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Want {
    pub secret: String,
    pub keys: Vec<String>,
    pub if_held: Vec<String>,
}

impl Want {
    /// Every key kept from the one GET.
    pub fn all(&self) -> Vec<String> {
        let maybe = self.if_held.iter().filter(|it| !self.keys.contains(it));
        self.keys.iter().chain(maybe).cloned().collect()
    }

    /// As the question names it: `db-auth (password)`, `pg-env (whichever of
    /// POSTGRES_PASSWORD, POSTGRESQL_PASSWORD it holds)`.
    pub fn said(&self) -> String {
        let mut parts = Vec::new();
        if !self.keys.is_empty() {
            parts.push(self.keys.join(", "));
        }
        let maybe: Vec<_> = self.if_held.iter().filter(|it| !self.keys.contains(it)).collect();
        match &maybe[..] {
            [] => {}
            [one] => parts.push(format!("{one} if it holds it")),
            many => {
                let names: Vec<_> = many.iter().map(|it| it.as_str()).collect();
                parts.push(format!("whichever of {} it holds", names.join(", ")));
            }
        }
        format!("{} ({})", self.secret, parts.join("; "))
    }
}

/// What was read of the Secrets the person agreed to: each value by `secret/key`, and which
/// Secrets answered — a key one of those doesn't hold is then known not to be there. Kept in
/// memory for the one connection, and dropped with it.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Read {
    pub values: BTreeMap<String, String>,
    pub read: BTreeSet<String>,
}

/// Never a value: a read printed says only what it holds.
impl fmt::Debug for Read {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.debug_struct("Read")
            .field("keys", &self.values.keys().collect::<Vec<_>>())
            .field("read", &self.read)
            .finish()
    }
}

/// A database pod: its kind, its container and the port it serves on, and where its user,
/// database and password come from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub kind: DatabaseKind,
    pub container: String,
    pub image: String,
    /// The container's port the database serves on: the forward's far end.
    pub port: i64,
    /// Each field's sources in the order the image reads its names: the first given wins —
    /// an `envFrom` Secret's key giving way to the next once the Secret, read, doesn't hold
    /// it.
    pub user: Vec<Source>,
    pub database: Vec<Source>,
    pub password: Vec<Source>,
    /// MySQL's root password: the image makes the app's user only given its password too,
    /// else the user is root — decided once what was read is known. Empty when the app's
    /// user is sure.
    pub root_password: Vec<Source>,
    /// The user and database the image starts with when its env says none.
    pub default_user: String,
    pub default_database: Option<String>,
}

impl Target {
    fn new(kind: DatabaseKind, container: &str, image: &str, port: i64) -> Self {
        Target {
            kind,
            container: container.into(),
            image: image.into(),
            port,
            user: Vec::new(),
            database: Vec::new(),
            password: Vec::new(),
            root_password: Vec::new(),
            default_user: String::new(),
            default_database: None,
        }
    }

    /// The Secrets its env refers to, each with the keys wanted from it: what one GET each,
    /// on the person's ask, would read.
    pub fn wants(&self) -> Vec<Want> {
        let mut wants: Vec<Want> = Vec::new();
        let all = self.user.iter().chain(&self.database).chain(&self.password);
        for source in all.chain(&self.root_password) {
            let (name, key, is_sure) = match source {
                Source::Secret { name, key } => (name, key, true),
                Source::SecretIfHeld { name, key } => (name, key, false),
                Source::Literal(_) | Source::Elsewhere => continue,
            };
            let at = match wants.iter().position(|it| it.secret == *name) {
                Some(at) => at,
                None => {
                    wants.push(Want { secret: name.clone(), ..Want::default() });
                    wants.len() - 1
                }
            };
            let want = &mut wants[at];
            let keys = if is_sure { &mut want.keys } else { &mut want.if_held };
            if !keys.contains(key) {
                keys.push(key.clone());
            }
        }
        wants
    }

    /// Whether the password is one only a Secret holds.
    pub fn is_password_in_secret(&self) -> bool {
        self.password.iter().chain(&self.root_password).any(|it| it.secret().is_some())
    }
}

/// The objects of a list — none when anything in it is no object, as Swift's cast has it.
fn objects(list: &Value) -> Vec<&Map<String, Value>> {
    let all: Option<Vec<_>> = list.as_array().into_iter().flatten().map(Value::as_object).collect();
    all.unwrap_or_default()
}

fn containers(pod: &Value) -> Vec<&Map<String, Value>> {
    objects(&pod["spec"]["containers"])
}

/// The first container whose image is a database the Database client speaks; `None` when
/// none is.
pub fn detect(pod: &Value) -> Option<Target> {
    containers(pod).into_iter().find_map(target)
}

fn target(container: &Map<String, Value>) -> Option<Target> {
    let image = container.get("image")?.as_str()?;
    let client = kind_of_image(image)?;
    let (kind, inside) = client.database()?;
    let names = ImageEnv::of_client(client);
    let env = env(container);
    let ports = container.get("ports").map(objects).unwrap_or_default();
    let is_tcp = |it: &&Map<String, Value>| {
        it.get("protocol").and_then(Value::as_str).unwrap_or("TCP") == "TCP"
    };
    let declared: Vec<i64> = ports
        .into_iter()
        .filter(is_tcp)
        .filter_map(|it| it.get("containerPort").and_then(whole))
        .collect();
    let name = container.get("name").and_then(Value::as_str).unwrap_or_default();
    let mut target = Target::new(kind, name, image, port(kind, inside, &declared));
    // A name's source, then the next names' while it is an envFrom Secret's key that may
    // not be there.
    let sources = |names: &[&str]| {
        let mut found = Vec::new();
        for value in names.iter().filter_map(|it| env.get(*it)) {
            found.push(value.clone());
            if !matches!(value, Source::SecretIfHeld { .. }) {
                break;
            }
        }
        found
    };
    let is_sure =
        |sources: &[Source]| sources.iter().any(|it| !matches!(it, Source::SecretIfHeld { .. }));
    match kind {
        DatabaseKind::Postgres => {
            target.user = sources(&names.user);
            target.database = sources(&names.database);
            target.password = sources(&names.password);
            target.default_user = "postgres".into();
        }
        // The image makes the app's user only given its password too; else root — which,
        // while an envFrom Secret may or may not hold them, is decided once it is read.
        DatabaseKind::Mysql | DatabaseKind::Mariadb => {
            let (user, password) = (sources(&names.user), sources(&names.password));
            if !(is_sure(&user) && is_sure(&password)) {
                target.root_password = sources(&names.root_password);
            }
            if !user.is_empty() && !password.is_empty() {
                (target.user, target.password) = (user, password);
            }
            target.database = sources(&names.database);
            target.default_user = "root".into();
            target.default_database = Some(String::new());
        }
        DatabaseKind::Clickhouse => {
            target.user = sources(&names.user);
            target.database = sources(&names.database);
            target.password = sources(&names.password);
            target.default_user = "default".into();
            target.default_database = Some("default".into());
        }
        // As Docker's: the official image has no password of its own, Bitnami's say theirs
        // here; no user, database 0.
        DatabaseKind::Redis => {
            target.password = sources(&names.password);
            target.default_database = Some(String::new());
        }
        // The official image's root user (in admin), or Bitnami's; none named: no auth.
        DatabaseKind::Mongodb => {
            target.user = sources(&names.root_user);
            target.password = sources(&names.root_password);
            target.database = sources(&names.database);
            target.default_database = Some(String::new());
        }
        _ => return None,
    }
    Some(target)
}

/// The ports an image serves another protocol on than the one the Database client speaks:
/// ClickHouse's native, its TLS and its replicas' (the client speaks its HTTP, 8123); MySQL's
/// X Protocol.
fn other_protocol_ports(kind: DatabaseKind) -> &'static [i64] {
    match kind {
        DatabaseKind::Clickhouse => &[9000, 9440, 9009],
        DatabaseKind::Mysql => &[33060],
        _ => &[],
    }
}

/// The forward's far end: the image's own port when it is declared or nothing is; else the
/// one port declared — unless that is one the image serves another protocol on.
pub fn port(kind: DatabaseKind, inside: i64, declared: &[i64]) -> i64 {
    match declared {
        [one] if *one != inside && !other_protocol_ports(kind).contains(one) => *one,
        _ => inside,
    }
}

/// The names the images' own table has, for the kinds the Database panel speaks.
fn all_names() -> Vec<&'static str> {
    let speaks = ClientKind::ALL.into_iter().filter(|it| it.database().is_some());
    speaks.flat_map(|it| ImageEnv::of_client(it).all()).collect()
}

/// A container's env by name, as Kubernetes merges it: `envFrom`'s Secrets give every key
/// they hold (under their prefix) — named here for the names a database image reads, each
/// only if the Secret holds it — and `env` wins over them. Values are kept as the spec has
/// them; nothing is read.
pub fn env(container: &Map<String, Value>) -> BTreeMap<String, Source> {
    let mut env = BTreeMap::new();
    let wanted = all_names();
    for source in container.get("envFrom").map(objects).unwrap_or_default() {
        let prefix = source.get("prefix").and_then(Value::as_str).unwrap_or_default();
        // A ConfigMap's keys aren't read: a name one may give stays unknown.
        let Some(secret) = source.get("secretRef").and_then(|it| it["name"].as_str()) else {
            continue;
        };
        for name in &wanted {
            if let Some(key) = name.strip_prefix(prefix).filter(|it| !it.is_empty()) {
                let source = Source::SecretIfHeld { name: secret.into(), key: key.into() };
                env.insert((*name).to_owned(), source);
            }
        }
    }
    for entry in container.get("env").map(objects).unwrap_or_default() {
        let Some(name) = entry.get("name").and_then(Value::as_str) else { continue };
        let reference = &entry.get("valueFrom").unwrap_or(&Value::Null)["secretKeyRef"];
        let value = match (entry.get("value").and_then(Value::as_str), reference) {
            (Some(""), _) => None,
            (Some(text), _) => Some(Source::Literal(text.into())),
            (None, reference) => match (reference["name"].as_str(), reference["key"].as_str()) {
                (Some(secret), Some(key)) if reference.is_object() => {
                    Some(Source::Secret { name: secret.into(), key: key.into() })
                }
                _ if entry.contains_key("valueFrom") => Some(Source::Elsewhere),
                _ => None,
            },
        };
        match value {
            Some(value) => env.insert(name.into(), value),
            None => env.remove(name),
        };
    }
    env
}

/// A field's value from its sources and what was read: given when one names it — its value
/// `None` while unknown (a Secret not read, a ConfigMap's key) or, without `literal`, written
/// in the spec. An envFrom Secret's key the Secret, read, doesn't hold gives way to the next.
pub fn resolve(sources: &[Source], read: &Read, literal: bool) -> (bool, Option<String>) {
    for source in sources {
        match source {
            Source::Literal(text) => return (true, literal.then(|| text.clone())),
            Source::Secret { name, key } => {
                return (true, read.values.get(&format!("{name}/{key}")).cloned());
            }
            Source::SecretIfHeld { name, key } => {
                if let Some(value) = read.values.get(&format!("{name}/{key}")) {
                    return (true, Some(value.clone()));
                }
                if !read.read.contains(name) {
                    return (true, None);
                }
            }
            Source::Elsewhere => return (true, None),
        }
    }
    (false, None)
}

/// Valid UTF-8 without control characters but newlines and tabs.
pub fn is_text(bytes: &[u8]) -> bool {
    let is_control = |it: char| (it < ' ' && !"\n\r\t".contains(it)) || it == '\u{7f}';
    std::str::from_utf8(bytes).is_ok_and(|it| !it.chars().any(is_control))
}

/// The keys `wanted` names of a Secret read on the person's ask, as text: every other value
/// is left with the answer, to go when the caller drops it. A value that isn't text is none.
pub fn take(values: &BTreeMap<String, Vec<u8>>, wanted: &[String]) -> BTreeMap<String, String> {
    let text = |key: &String| {
        let value = values.get(key).filter(|it| is_text(it))?;
        Some((key.clone(), String::from_utf8_lossy(value).into_owned()))
    };
    wanted.iter().filter_map(text).collect()
}

/// The Database client's connection to the pod through its forward: the loopback and the
/// forward's local port, the user and database the env writes — or what `read` holds of the
/// Secrets the person agreed to read — and the password only from `read`: one written in the
/// spec is left for the person to type. MySQL's app user only with its password, else root
/// with root's.
pub fn connection(
    target: &Target,
    pod: &str,
    context: &str,
    namespace: &str,
    local_port: i64,
    read: &Read,
) -> Guess {
    let mut user = resolve(&target.user, read, true);
    let mut password = resolve(&target.password, read, false);
    let is_mysql = matches!(target.kind, DatabaseKind::Mysql | DatabaseKind::Mariadb);
    if is_mysql && !(user.0 && password.0) {
        user = (false, None);
        password = resolve(&target.root_password, read, false);
    }
    let name = format!("{pod} · {context}/{namespace}");
    let mut connection = Connection::new(UNSAVED_ID, name, target.kind);
    connection.host = LOOPBACK.into();
    connection.port = Some(local_port);
    connection.user = user.1.unwrap_or_else(|| target.default_user.clone());
    connection.database = resolve(&target.database, read, true)
        .1
        .or_else(|| target.default_database.clone())
        .unwrap_or_else(|| connection.user.clone());
    // Through kubectl's forward to the pod: whether the server speaks TLS is its own —
    // asked for, not required.
    connection.ssl_mode = SslMode::Prefer;
    if target.kind == DatabaseKind::Mongodb {
        // MongoDB doesn't negotiate TLS; a root user is admin's.
        connection.ssl_mode = SslMode::Disable;
        if !connection.user.is_empty() {
            connection.auth_source = "admin".into();
        }
    }
    Guess { connection, password: password.1, note: None }
}

/// What a saved connection remembers of where it was made: the context, the namespace, what
/// keeps the pod, and the port the forward went to — a StatefulSet's pod too, which is
/// forwarded to again while it is ready.
pub fn origin(
    context: &str,
    namespace: &str,
    (owner, name): (PodOwner, &str),
    pod: Option<&str>,
    port: i64,
) -> Origin {
    let pod = pod.filter(|_| owner == PodOwner::Statefulset).map(str::to_owned);
    let place = Pod {
        context: context.into(),
        namespace: namespace.into(),
        owner,
        name: name.into(),
        pod,
        port,
    };
    Origin::new(Place::Pod(place), None)
}

/// A workload's template read as a pod; a pod itself.
pub fn pod_like(object: &Value) -> &Value {
    match &object["spec"]["template"] {
        template @ Value::Object(_) => template,
        _ => object,
    }
}

/// What keeps a pod: its StatefulSet, or its Deployment by its ReplicaSet's name without the
/// template's hash. `None` for any other.
pub fn controller(pod: &Value) -> Option<(PodOwner, String)> {
    let metadata = &pod["metadata"];
    let owners = objects(&metadata["ownerReferences"]);
    let owner = owners.into_iter().find(|it| it.get("controller") == Some(&Value::Bool(true)))?;
    let name = owner.get("name")?.as_str().filter(|it| !it.is_empty())?;
    match owner.get("kind")?.as_str()? {
        "StatefulSet" => Some((PodOwner::Statefulset, name.into())),
        "ReplicaSet" => {
            let hash = metadata["labels"]["pod-template-hash"].as_str()?;
            let deployment = name.strip_suffix(hash)?.strip_suffix('-')?;
            (!deployment.is_empty()).then(|| (PodOwner::Deployment, deployment.into()))
        }
        _ => None,
    }
}

/// `db-0`, `db-12` of `db`.
pub fn is_member(pod: &str, set: &str) -> bool {
    let ordinal = pod.strip_prefix(set).and_then(|it| it.strip_prefix('-'));
    ordinal.is_some_and(|it| !it.is_empty() && it.chars().all(char::is_numeric))
}

#[cfg(test)]
mod tests;
