//! Where a state is kept: the backend a configuration names, or `init` wrote
//! down, by the settings that say where; and whether two of them are the same.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fmt;
use std::path::{Component, Path, PathBuf};

use overterm_masking::MASK;
use overterm_masking::url;
use serde::Deserialize;
use serde_json::value::RawValue;

use crate::hcl::{Block, Expression};
use crate::json::{Json, Key};
use crate::read::Error;
use crate::said;

/// What is read of a backend: where the state is, and what a person may have
/// marked as production. A `password`, an `access_key`, a `token`, a `conn_str`
/// is none of it.
const SETTINGS: [&str; 21] = [
    "address",
    "bucket",
    "config_context",
    "container_name",
    "dynamodb_table",
    "endpoint",
    "hostname",
    "key",
    "namespace",
    "organization",
    "path",
    "prefix",
    "profile",
    "region",
    "role_arn",
    "schema_name",
    "secret_suffix",
    "storage_account_name",
    "use_lockfile",
    "workspace_dir",
    "workspace_key_prefix",
];

/// What S3's `endpoint` is called since 1.6.
const ENDPOINTS: &str = "endpoints";

/// A longer value is no name of anything.
const LONGEST: usize = 1024;

/// Settings by name, those with a value that is written out.
pub type Settings = BTreeMap<&'static str, String>;

/// How the names of Amazon's own servers end, China's too.
const AMAZONS: [&str; 3] = [".amazonaws.com", ".amazonaws.com.cn", ".api.aws"];

/// The workspace every root has, and has selected as long as nobody chose one.
pub const DEFAULT: &str = "default";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Backend {
    /// `s3`, `gcs`, `local`, `http`, `remote`…, or `cloud` for that block.
    pub kind: String,
    pub settings: Settings,
    /// Of those that are read, the ones that are there and have no value here: they have to
    /// be worked out, or are no name of anything.
    pub unsaid: Vec<&'static str>,
    pub workspaces: Workspaces,
}

/// Which workspaces a `cloud` block or a `remote` backend names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Workspaces {
    Unsaid,
    /// Always this one.
    One(String),
    /// Those that begin so, chosen by what comes after.
    Prefix(String),
    /// Those with these tags, chosen by name.
    Tags,
}

impl Backend {
    pub fn new(kind: &str) -> Self {
        Self {
            kind: said::cut(&said::escaped(kind), 60).into_owned(),
            settings: Settings::new(),
            unsaid: Vec::new(),
            workspaces: Workspaces::Unsaid,
        }
    }

    /// From `backend "s3" { … }` or `cloud { … }`.
    pub(crate) fn of(kind: &str, block: &Block) -> Self {
        let mut backend = Self::new(kind);
        for (name, value) in &block.body.attributes {
            backend.set(name, value);
        }
        if let Some(workspaces) = block.body.blocks("workspaces").last() {
            backend.workspaces = Workspaces::of(&workspaces.body.attributes);
        }
        backend
    }

    /// From what `data "terraform_remote_state"` has for its `config`.
    pub(crate) fn of_fields(kind: &str, fields: &[(Cow<str>, Expression)]) -> Self {
        let mut backend = Self::new(kind);
        for (name, value) in fields {
            match (&**name, value) {
                ("workspaces", Expression::Object(names)) => {
                    backend.workspaces = Workspaces::of(names);
                }
                _ => backend.set(name, value),
            }
        }
        backend
    }

    fn set(&mut self, name: &str, value: &Expression) {
        let (name, value) = match (name, value) {
            // One for every service of Amazon's. The state is in the first.
            (ENDPOINTS, Expression::Object(services)) => {
                let Some((_, value)) = services.iter().find(|(name, _)| name == "s3") else {
                    return;
                };
                ("endpoint", value)
            }
            (ENDPOINTS, _) => ("endpoint", value),
            _ => (name, value),
        };
        match setting(&SETTINGS, name, value) {
            Some((name, value)) => _ = self.settings.insert(name, value),
            None => self.unsaid.extend(SETTINGS.iter().find(|known| **known == name)),
        }
    }

    pub fn setting(&self, name: &str) -> Option<&str> {
        self.settings.get(name).map(String::as_str)
    }

    /// The state's own place in `workspace`, for a root in the folder `root`.
    /// `None` where the settings don't say it: some were given to `init` alone,
    /// have to be worked out, or say it only together with a password (`pg`).
    pub fn identity(&self, workspace: &str, root: &Path) -> Option<Identity> {
        if !self.unsaid.is_empty() {
            return None;
        }
        let setting = |name| self.setting(name);
        let is_default = workspace == DEFAULT;
        let location = match &*self.kind {
            "local" => as_written(&self.local_state(workspace, root).to_string_lossy()),
            "s3" => {
                let (bucket, key) = (setting("bucket")?, setting("key")?);
                let prefix = setting("workspace_key_prefix").unwrap_or("env:");
                let server = self.server().map(|server| server + "/").unwrap_or_default();
                match is_default {
                    true => format!("{server}{bucket}/{key}"),
                    false => format!("{server}{bucket}/{prefix}/{workspace}/{key}"),
                }
            }
            "gcs" => {
                let prefix = setting("prefix").unwrap_or_default().trim_end_matches('/');
                let folder = if prefix.is_empty() { "" } else { "/" };
                format!("{}{folder}{prefix}/{workspace}.tfstate", setting("bucket")?)
            }
            "azurerm" => {
                let account = setting("storage_account_name")?;
                let (container, key) = (setting("container_name")?, setting("key")?);
                match is_default {
                    true => format!("{account}/{container}/{key}"),
                    false => format!("{account}/{container}/{key}env:{workspace}"),
                }
            }
            "kubernetes" => {
                let suffix = setting("secret_suffix")?;
                let namespace = setting("namespace").map(|name| format!("{name}/"));
                format!("{}tfstate-{workspace}-{suffix}", namespace.unwrap_or_default())
            }
            "http" => host_and_path(setting("address")?)?,
            "cloud" | "remote" => {
                let organization = setting("organization")?;
                match &self.workspaces {
                    Workspaces::One(name) => format!("{organization}/{name}"),
                    Workspaces::Prefix(prefix) => format!("{organization}/{prefix}{workspace}"),
                    Workspaces::Tags => format!("{organization}/{workspace}"),
                    Workspaces::Unsaid => return None,
                }
            }
            _ => return None,
        };
        Some(Identity { backend: self.kind.clone(), location })
    }

    /// Whose buckets an `s3` means, where they aren't Amazon's: every server has its own.
    /// Amazon's have one name each for all who use them, whichever of its addresses is asked.
    fn server(&self) -> Option<String> {
        let endpoint = self.setting("endpoint")?;
        let port = if endpoint.starts_with("https:") { ":443" } else { ":80" };
        let server = host_and_path(endpoint)?;
        let (host, path) = server.split_at(server.find('/').unwrap_or(server.len()));
        let host = host.strip_suffix(port).unwrap_or(host);
        let is_amazons = AMAZONS.iter().any(|ending| host.ends_with(ending));
        (!is_amazons).then(|| format!("{host}{}", path.trim_end_matches('/')))
    }

    /// The file a local backend keeps `workspace`'s state in: `path` is the
    /// default one's alone.
    pub fn local_state(&self, workspace: &str, root: &Path) -> PathBuf {
        without_dots(&self.local_file(workspace, root))
    }

    /// The same as it is written, which is how terraform opens it.
    pub(crate) fn local_file(&self, workspace: &str, root: &Path) -> PathBuf {
        match workspace {
            DEFAULT => root.join(self.setting("path").unwrap_or("terraform.tfstate")),
            _ => self.local_workspaces(root).join(workspace).join("terraform.tfstate"),
        }
    }

    /// The folder with a folder for each of its other workspaces.
    pub fn local_workspaces(&self, root: &Path) -> PathBuf {
        root.join(self.setting("workspace_dir").unwrap_or("terraform.tfstate.d"))
    }

    /// As a root's line says it: `s3 · acme-tfstate/net.tfstate · eu-west-1`.
    pub fn summary(&self, workspace: &str) -> String {
        let setting = |name| self.setting(name);
        let and = |name| setting(name).map(|value| format!("/{value}")).unwrap_or_default();
        let place = match &*self.kind {
            "local" if workspace == DEFAULT => {
                Some(setting("path").unwrap_or("terraform.tfstate").to_owned())
            }
            "local" => {
                let folder = setting("workspace_dir").unwrap_or("terraform.tfstate.d");
                Some(format!("{folder}/{workspace}/terraform.tfstate"))
            }
            "s3" => setting("bucket").map(|bucket| {
                let server = self.server().map(|server| server + "/").unwrap_or_default();
                format!("{server}{bucket}{}", and("key"))
            }),
            "gcs" => setting("bucket").map(|bucket| format!("{bucket}{}", and("prefix"))),
            "azurerm" => setting("storage_account_name")
                .map(|account| format!("{account}{}{}", and("container_name"), and("key"))),
            "kubernetes" => {
                setting("secret_suffix").map(|suffix| format!("tfstate-{workspace}-{suffix}"))
            }
            "http" => setting("address").and_then(host_and_path),
            "cloud" | "remote" => {
                setting("organization").map(|organization| match &self.workspaces {
                    Workspaces::One(name) => format!("{organization}/{name}"),
                    Workspaces::Prefix(prefix) => format!("{organization}/{prefix}*"),
                    Workspaces::Tags | Workspaces::Unsaid => organization.to_owned(),
                })
            }
            _ => None,
        };
        let region = setting("region").filter(|_| self.kind == "s3").map(str::to_owned);
        let parts: Vec<String> = [Some(self.kind.clone()), place, region]
            .into_iter()
            .flatten()
            .map(|part| said::cut(&said::escaped(&part), said::SHORT).into_owned())
            .collect();
        parts.join(" · ")
    }

    /// Whether the configuration, which this is of, says anything else than what
    /// `init` wrote down. Terraform wants another `init` then, and goes on
    /// reading the state that was written down until it has one.
    pub fn has_changed_since(&self, init: &Self) -> bool {
        // Not where the state is, only how it is locked.
        let settings = self.settings.iter().filter(|(name, _)| **name != "use_lockfile");
        let mut settings = settings.map(|(name, value)| (init.setting(name), &**value));
        self.kind != init.kind
            || self.workspaces != init.workspaces
            || settings.any(|(written, value)| written != Some(value))
    }
}

impl Workspaces {
    fn of(fields: &[(Cow<str>, Expression)]) -> Self {
        let value = |name| fields.iter().find(|field| field.0 == name).map(|field| &field.1);
        let text = |name| value(name).and_then(Expression::text).and_then(kept);
        if let Some(name) = text("name") {
            return Self::One(name);
        }
        if let Some(prefix) = text("prefix") {
            return Self::Prefix(prefix);
        }
        if value("tags").is_some() { Self::Tags } else { Self::Unsaid }
    }
}

/// One of `known`, where its value is written out and may be kept.
pub(crate) fn setting(
    known: &[&'static str],
    name: &str,
    value: &Expression,
) -> Option<(&'static str, String)> {
    let name = known.iter().find(|known| **known == name)?;
    let value = match value {
        Expression::Bool(is_so) => is_so.to_string(),
        Expression::Text(text) if ["address", "endpoint"].contains(name) => {
            without_query(&kept(text)?)?
        }
        Expression::Text(text) => kept(text)?,
        _ => return None,
    };
    Some((name, value))
}

/// A text that says something, without whoever signs in to it if it is an address.
pub(crate) fn kept(text: &str) -> Option<String> {
    let is_one = !text.is_empty() && text.len() <= LONGEST;
    is_one.then(|| url::without_userinfo(text).into_owned())
}

/// An address without what comes after its path: a token often does. One without
/// a scheme is none to Terraform, and who signs in to it can't be told.
fn without_query(address: &str) -> Option<String> {
    let place = address.split(['?', '#']).next().unwrap_or_default().trim();
    place.contains("://").then(|| place.to_owned())
}

/// Where a module comes from, with nothing but its version after the `?`: git's
/// takes a key there, and S3's a secret.
pub(crate) fn module_source(source: &str) -> Option<String> {
    const SHOWN: [&str; 6] = ["archive", "checksum", "depth", "ref", "rev", "version"];
    let source = kept(source)?;
    let Some((place, query)) = source.split_once('?') else { return Some(source) };
    let shown = query.split('&').map(|pair| match pair.split_once('=') {
        Some((name, _)) if !SHOWN.contains(&name) => format!("{name}={MASK}"),
        _ => pair.to_owned(),
    });
    Some(format!("{place}?{}", shown.collect::<Vec<_>>().join("&")))
}

/// `state.acme.test:8443/s/acme`: the host is the same in any case, the scheme is
/// how it is asked.
fn host_and_path(address: &str) -> Option<String> {
    let rest = address.split_once("://")?.1;
    let end = rest.find('/').unwrap_or(rest.len());
    let (host, path) = rest.split_at(end);
    (!host.is_empty()).then(|| format!("{}{path}", host.to_ascii_lowercase()))
}

/// A path of Windows' in its one spelling, whoever has asked the system for it: `\\?\C:\a`
/// is `C:\a`, `\\?\UNC\server\a` is `\\server\a`, and a drive has a capital letter. No path of
/// another system begins like one.
fn as_written(path: &str) -> String {
    let is_on_a_drive = |path: &str| {
        let start = path.as_bytes();
        start.len() > 2 && start[0].is_ascii_alphabetic() && start[1] == b':' && start[2] == b'\\'
    };
    let path = match path.strip_prefix(r"\\?\") {
        Some(rest) if is_on_a_drive(rest) => rest,
        Some(rest) => match rest.strip_prefix(r"UNC\") {
            Some(share) => return format!(r"\\{share}"),
            None => path,
        },
        None => path,
    };
    match is_on_a_drive(path) {
        true => path[..1].to_ascii_uppercase() + &path[1..],
        false => path.to_owned(),
    }
}

/// `path` with its `.` and `..` worked out, as they are written: nothing is asked
/// of the disk.
pub(crate) fn without_dots(path: &Path) -> PathBuf {
    let mut plain = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            // Above the top there is only the top.
            Component::ParentDir => _ = plain.pop(),
            part => plain.push(part),
        }
    }
    plain
}

/// Which state it is, whoever reads or writes it: two roots with the same one
/// share it, in two worktrees or under two names.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Identity {
    pub backend: String,
    pub location: String,
}

impl fmt::Display for Identity {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        write!(out, "{} {}", self.backend, said::escaped(&self.location))
    }
}

/// What `init` wrote down of the backend, in `.terraform/terraform.tfstate`:
/// all of it, with a password that was given to `init` alone. `Ok(None)` where it
/// names no backend.
pub fn written_down(json: &[u8]) -> Result<Option<Backend>, Error> {
    #[derive(Deserialize)]
    struct Record<'a> {
        #[serde(borrow, default)]
        backend: Option<Written<'a>>,
        #[serde(borrow, default)]
        state_store: Option<Written<'a>>,
    }
    #[derive(Deserialize)]
    struct Written<'a> {
        #[serde(borrow, rename = "type")]
        kind: Cow<'a, str>,
        #[serde(borrow, default)]
        config: Option<BTreeMap<Key<'a>, &'a RawValue>>,
    }
    let record: Record = serde_json::from_slice(json)?;
    let Some(written) = record.backend.or(record.state_store) else { return Ok(None) };
    let mut backend = Backend::new(&written.kind);
    for (Key(name), raw) in written.config.unwrap_or_default() {
        if !["workspaces", ENDPOINTS].contains(&&*name) && !SETTINGS.contains(&&*name) {
            continue;
        }
        // One that can't be read is there all the same.
        let read = Json::read(raw);
        if name == ENDPOINTS && read.is_err() {
            backend.set(ENDPOINTS, &Expression::Other);
            continue;
        }
        let value = read.unwrap_or(Json::List(Vec::new()));
        match (&*name, value) {
            // A list with one in it, from some versions.
            ("workspaces", Json::List(items)) => {
                for item in items {
                    backend.workspaces = Workspaces::written(item);
                }
            }
            ("workspaces", item) => backend.workspaces = Workspaces::written(item),
            // One that nobody set.
            (_, Json::Null) => {}
            (ENDPOINTS, value) => {
                let all = match value {
                    // A list with one in it, from some versions.
                    Json::List(items) => items,
                    value => vec![value],
                };
                for mut value in all {
                    if let Json::Object(services) = &mut value {
                        services.retain(|_, value| !value.is_null());
                    }
                    backend.set(ENDPOINTS, &Expression::from_json(value));
                }
            }
            (name, value) => backend.set(name, &Expression::from_json(value)),
        }
    }
    Ok(Some(backend))
}

impl Workspaces {
    fn written(json: Json) -> Self {
        // What isn't set is written down as null.
        let Json::Object(mut fields) = json else { return Self::Unsaid };
        fields.retain(|_, value| !value.is_null());
        Self::of(Expression::from_json(Json::Object(fields)).fields())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_of_windows_has_one_spelling() {
        for (path, is) in [
            (r"\\?\C:\work\acme\terraform.tfstate", r"C:\work\acme\terraform.tfstate"),
            (r"c:\work\acme\terraform.tfstate", r"C:\work\acme\terraform.tfstate"),
            (r"\\?\UNC\files\acme\a.tfstate", r"\\files\acme\a.tfstate"),
            (r"\\files\acme\a.tfstate", r"\\files\acme\a.tfstate"),
            (r"\\?\Volume{4c1b}\a.tfstate", r"\\?\Volume{4c1b}\a.tfstate"),
            ("/work/c:/acme.tfstate", "/work/c:/acme.tfstate"),
        ] {
            assert_eq!(as_written(path), is, "{path}");
        }
    }
}
