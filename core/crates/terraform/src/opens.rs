//! What an output leads to: a page in a browser, a database, a cluster that a kubeconfig may
//! have.
//!
//! Of a sensitive output, and of what is masked in another, nothing is said. What an output
//! says comes from whoever wrote the configuration: an address is one of the web's and has no
//! name or password in it, of a database's no name or password is kept, and a cluster's name
//! is written into no command as it is unless it is a plain word.

use crate::state::Output;
use crate::value::Value;

/// So deep, so many, and so long.
const DEEPEST: usize = 2;
const MOST: usize = 64;
const LONGEST: usize = 2048;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opens {
    /// An address of the web's.
    Web(String),
    Database(Database),
    Cluster(Cluster),
}

/// What a database is taken for: the form lets it be another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Engine {
    Postgres,
    Mysql,
    Mariadb,
    Redshift,
    Clickhouse,
}

/// Where a database is. Who may in there is never read from an output.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Database {
    /// What it is called: the output's name, and those within it.
    pub path: String,
    pub engine: Engine,
    /// In small letters.
    pub host: String,
    pub port: Option<u16>,
    pub name: Option<String>,
}

/// Whose cluster it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Service {
    Eks,
    Gke,
    Aks,
}

impl Service {
    pub fn name(self) -> &'static str {
        match self {
            Self::Eks => "EKS",
            Self::Gke => "GKE",
            Self::Aks => "AKS",
        }
    }
}

/// A cluster that an output names, by its name or by where its API is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cluster {
    pub service: Service,
    pub name: Option<String>,
    /// The host alone, in small letters.
    pub server: Option<String>,
}

/// The first of each kind that is in it.
pub fn opens(output: &Output) -> Vec<Opens> {
    let Some(value) = output.value.as_ref().filter(|_| !output.is_sensitive) else {
        return Vec::new();
    };
    let mut texts = Vec::new();
    gather(value, output.name.clone(), None, 0, &mut texts);
    let (mut web, mut database) = (None, None);
    let mut cluster: Option<Cluster> = None;
    for Text { path, text, port } in &texts {
        if let Some(found) = Cluster::said(path, text) {
            match &mut cluster {
                Some(known) => {
                    known.name = known.name.take().or(found.name);
                    known.server = known.server.take().or(found.server);
                }
                None => cluster = Some(found),
            }
        } else if host_of(text).is_some() {
            web.get_or_insert_with(|| Opens::Web((*text).to_owned()));
        } else if database.is_none() {
            database = Database::said(path, text, *port).map(Opens::Database);
        }
    }
    web.into_iter().chain(database).chain(cluster.map(Opens::Cluster)).collect()
}

struct Text<'v> {
    /// The names that lead to it.
    path: String,
    text: &'v str,
    /// The `port` that stands beside it.
    port: Option<u16>,
}

/// The texts in it. None that something is masked in.
fn gather<'v>(
    value: &'v Value,
    path: String,
    port: Option<u16>,
    depth: usize,
    all: &mut Vec<Text<'v>>,
) {
    if depth > DEEPEST || all.len() >= MOST {
        return;
    }
    match value {
        Value::Text(text) => {
            let text = text.trim();
            if text.len() <= LONGEST && !text.contains('•') {
                all.push(Text { path, text, port });
            }
        }
        Value::List(items) => {
            items.iter().for_each(|it| gather(it, path.clone(), port, depth + 1, all));
        }
        Value::Object(fields) => {
            let port = match value.field("port") {
                Some(Value::Number(it) | Value::Text(it)) => port_of(it),
                _ => None,
            };
            fields.iter().for_each(|(name, it)| {
                gather(it, format!("{path}.{name}"), port, depth + 1, all);
            });
        }
        _ => {}
    }
}

/// Of an address of the web's, its host in small letters. `None` for anything else, and for
/// one with a name or a password in it.
fn host_of(text: &str) -> Option<String> {
    let (scheme, rest) = text.split_once("://")?;
    if !["http", "https"].iter().any(|it| scheme.eq_ignore_ascii_case(it)) {
        return None;
    }
    if !text.chars().all(|it| it.is_ascii_graphic() && !matches!(it, '\\' | '"' | '<' | '>')) {
        return None;
    }
    let whole = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = match whole.rsplit_once(':') {
        Some((host, port)) if port.chars().all(|it| it.is_ascii_digit()) => host,
        _ => whole,
    };
    (!host.is_empty() && !whole.contains('@')).then(|| host.to_ascii_lowercase())
}

fn port_of(text: &str) -> Option<u16> {
    text.parse().ok().filter(|it| *it > 0)
}

/// The words of names, in small letters: `Shop-DB.endpoint` has three.
fn words(text: &str) -> Vec<String> {
    let all = text.split(|it: char| !it.is_alphanumeric()).filter(|it| !it.is_empty());
    all.map(str::to_lowercase).collect()
}

impl Engine {
    fn of_scheme(scheme: &str) -> Option<Self> {
        Some(match scheme {
            "postgres" | "postgresql" => Self::Postgres,
            "mysql" => Self::Mysql,
            "mariadb" => Self::Mariadb,
            "redshift" => Self::Redshift,
            "clickhouse" => Self::Clickhouse,
            _ => return None,
        })
    }

    fn of_words(words: &[String]) -> Option<Self> {
        let has = |all: &[&str]| words.iter().any(|it| all.contains(&&**it));
        let all = [
            (Self::Redshift, &["redshift"][..]),
            (Self::Clickhouse, &["clickhouse"]),
            (Self::Mariadb, &["mariadb"]),
            (Self::Mysql, &["mysql"]),
            (Self::Postgres, &["postgres", "postgresql", "pg"]),
        ];
        all.into_iter().find(|it| has(it.1)).map(|it| it.0)
    }

    fn of_port(port: u16) -> Option<Self> {
        Some(match port {
            5432 => Self::Postgres,
            3306 => Self::Mysql,
            5439 => Self::Redshift,
            8123 | 8443 | 9000 => Self::Clickhouse,
            _ => return None,
        })
    }
}

impl Database {
    /// The words that make a host a database's, and those that say a text is where one is.
    const ITS: [&str; 11] = [
        "db",
        "database",
        "rds",
        "postgres",
        "postgresql",
        "mysql",
        "mariadb",
        "aurora",
        "redshift",
        "clickhouse",
        "sql",
    ];
    const WHERE: [&str; 10] = [
        "endpoint",
        "host",
        "hostname",
        "address",
        "fqdn",
        "url",
        "dsn",
        "connection",
        "writer",
        "reader",
    ];

    /// An address with a database's scheme, or a host whose names say that it is one's.
    fn said(path: &str, text: &str, beside: Option<u16>) -> Option<Self> {
        let made = |engine, host: &str, port, name: Option<&str>| {
            // One label alone is somebody's own network's, or no host at all.
            let is_part = |it: &str| {
                let is_known = |it: char| it.is_ascii_alphanumeric() || it == '-';
                !it.is_empty() && !it.starts_with('-') && it.chars().all(is_known)
            };
            let is_host = host.contains('.') && host.len() <= 253 && host.split('.').all(is_part);
            let is_name = |it: &&str| {
                let is_known = |it: char| it.is_ascii_alphanumeric() || matches!(it, '-' | '_');
                !it.is_empty() && it.chars().all(is_known)
            };
            let (path, host) = (path.to_owned(), host.to_ascii_lowercase());
            let name = name.filter(is_name).map(str::to_owned);
            is_host.then_some(Self { path, engine, host, port, name })
        };
        let split = |whole: &str| match whole.split_once(':') {
            Some((host, port)) => Some((host.to_owned(), Some(port_of(port)?))),
            None => Some((whole.to_owned(), None)),
        };
        if let Some((scheme, rest)) = text.split_once("://") {
            let engine = Engine::of_scheme(&scheme.to_ascii_lowercase())?;
            let whole = rest.split(['/', '?', '#']).next().unwrap_or_default();
            let name = rest[whole.len()..].strip_prefix('/');
            let name = name.and_then(|it| it.split(['?', '#']).next());
            // Who and with what is left out: that is typed in the form.
            let (host, port) = split(whole.rsplit_once('@').map_or(whole, |it| it.1))?;
            return made(engine, &host, port, name);
        }
        let (host, port) = split(text)?;
        let (named, of_host) = (words(path), words(&host));
        let has = |words: &[String], all: &[&str]| words.iter().any(|it| all.contains(&&**it));
        if !has(&named, &Self::WHERE) || !(has(&named, &Self::ITS) || has(&of_host, &Self::ITS)) {
            return None;
        }
        let port = port.or(beside);
        let engine = Engine::of_words(&[named, of_host].concat());
        let engine = engine.or(port.and_then(Engine::of_port)).unwrap_or(Engine::Postgres);
        made(engine, &host, port, None)
    }
}

impl Cluster {
    /// What a text under these names says of one: the ARN or the API's address of EKS, the
    /// address of AKS, a cluster's ID of GKE, or an address of numbers that is called GKE's.
    fn said(path: &str, text: &str) -> Option<Self> {
        let named = |service, name: &str| {
            let name = Some(name.to_owned()).filter(|it| !it.is_empty())?;
            Some(Self { service, name: Some(name), server: None })
        };
        if text.starts_with("arn:aws") && text.split(':').nth(2) == Some("eks") {
            return named(Service::Eks, text.split_once(":cluster/")?.1);
        }
        let parts: Vec<&str> = text.split('/').collect();
        if let ["projects", _, "locations" | "zones", _, "clusters", name] = parts[..] {
            return named(Service::Gke, name);
        }
        let host = host_of(text).unwrap_or_else(|| text.to_ascii_lowercase());
        let is_host = |it: char| it.is_ascii_alphanumeric() || matches!(it, '.' | '-');
        if !host.chars().all(is_host) {
            return None;
        }
        let at = |service| Some(Self { service, name: None, server: Some(host.clone()) });
        if host.ends_with(".eks.amazonaws.com") {
            return at(Service::Eks);
        }
        if host.ends_with(".azmk8s.io") {
            return at(Service::Aks);
        }
        let path = path.to_lowercase();
        let has = |word| path.split(|it: char| !it.is_alphanumeric()).any(|it| it == word);
        let is_numbers = host.parse::<std::net::Ipv4Addr>().is_ok();
        if is_numbers && has("gke") && has("endpoint") { at(Service::Gke) } else { None }
    }

    /// The context that is this cluster's, of those with their names, their clusters' names
    /// and addresses. By the address first. One whose address is known to be another isn't
    /// it, whatever it is called.
    pub fn context<'c>(
        &self,
        contexts: impl Iterator<Item = (&'c str, &'c str, Option<&'c str>)> + Clone,
    ) -> Option<&'c str> {
        let server = |it: Option<&str>| it.and_then(host_of);
        if let Some(own) = &self.server {
            let mut same = contexts.clone().filter(|it| server(it.2).as_ref() == Some(own));
            if let Some(found) = same.next() {
                return Some(found.0);
            }
        }
        let name = self.name.as_deref()?;
        let is_it = |label: &str| {
            let before = label.strip_suffix(name);
            before.is_some_and(|it| it.is_empty() || it.ends_with(['/', '_', '@']))
        };
        let mut possible = contexts.filter(|it| self.server.is_none() || server(it.2).is_none());
        possible.find(|it| is_it(it.1) || is_it(it.0)).map(|it| it.0)
    }

    /// Where no context is: what adds one, for the person to run.
    pub fn missing(&self) -> String {
        let is_plain = |it: &&str| {
            !it.starts_with('-')
                && it.chars().all(|it| it.is_ascii_alphanumeric() || matches!(it, '-' | '_' | '.'))
        };
        let name = self.name.as_deref().filter(is_plain).unwrap_or("<name>");
        let adds = match self.service {
            Service::Eks => format!("aws eks update-kubeconfig --name {name}"),
            Service::Gke => format!("gcloud container clusters get-credentials {name}"),
            Service::Aks => {
                format!("az aks get-credentials --name {name} --resource-group <group>")
            }
        };
        let service = self.service.name();
        format!("No kubeconfig context is of this {service} cluster. In a terminal: {adds}")
    }
}
