//! What an output leads to: a page in a browser, a cluster that a kubeconfig may have.
//!
//! Of a sensitive output, and of what is masked in another, nothing is said. What an output
//! says comes from whoever wrote the configuration: an address is one of the web's and has no
//! name or password in it, and a cluster's name is written into no command as it is unless
//! it is a plain word.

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
    Cluster(Cluster),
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
    gather(value, output.name.clone(), 0, &mut texts);
    let mut web = None;
    let mut cluster: Option<Cluster> = None;
    for (path, text) in &texts {
        if let Some(found) = Cluster::said(path, text) {
            match &mut cluster {
                Some(known) => {
                    known.name = known.name.take().or(found.name);
                    known.server = known.server.take().or(found.server);
                }
                None => cluster = Some(found),
            }
        } else if web.is_none() && host_of(text).is_some() {
            web = Some(Opens::Web((*text).to_owned()));
        }
    }
    web.into_iter().chain(cluster.map(Opens::Cluster)).collect()
}

/// The texts in it, each with the names that lead to it. None that something is masked in.
fn gather<'v>(value: &'v Value, path: String, depth: usize, all: &mut Vec<(String, &'v str)>) {
    if depth > DEEPEST || all.len() >= MOST {
        return;
    }
    match value {
        Value::Text(text) => {
            let text = text.trim();
            if text.len() <= LONGEST && !text.contains('•') {
                all.push((path, text));
            }
        }
        Value::List(items) => {
            items.iter().for_each(|it| gather(it, path.clone(), depth + 1, all));
        }
        Value::Object(fields) => {
            fields.iter().for_each(|(name, it)| {
                gather(it, format!("{path}.{name}"), depth + 1, all);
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
