//! What a folder's Terraform files say, without Terraform: read by name, from
//! what is written out. An expression is never worked out, and what isn't read
//! here can't be shown: a `password` in a backend, a variable's default.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::Deserialize;
use serde_json::value::RawValue;

use crate::backend::{Backend, Settings, kept, module_source, setting};
use crate::hcl::{Block, Body, Expression};
use crate::json::Json;
use crate::read::Error;

/// Of a provider's block, what says where it signs in.
const PROVIDER_SETTINGS: [&str; 7] =
    ["config_context", "host", "profile", "project", "region", "role_arn", "subscription_id"];

/// What the files of one folder say together.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Config {
    /// `None` where no file names one: then the state is a file of the folder's,
    /// or [`Self::unread`] says which file might have.
    pub backend: Option<Backend>,
    /// Every `required_version`, as one constraint.
    pub required_version: Option<String>,
    /// By the name the folder has for each.
    pub required_providers: BTreeMap<String, Address>,
    pub providers: Vec<Provider>,
    /// `aws_s3_bucket`, `data.aws_ami`, `ephemeral.random_password`….
    pub types: BTreeSet<String>,
    /// The providers that something names itself, in place of the one that its type has.
    pub chosen_providers: BTreeSet<String>,
    /// A resource runs a program of its own.
    pub has_provisioner: bool,
    pub remote_states: Vec<RemoteState>,
    pub modules: Vec<Module>,
    /// The AWS accounts of every ARN that is written out.
    pub accounts: BTreeSet<String>,
    pub has_blocks: bool,
    /// Files that say something nobody read, by name.
    pub unread: Vec<String>,
    /// Files with something in them that wasn't understood: half typed, or worse.
    pub half_read: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Provider {
    pub name: String,
    /// Which of several: `aws.eu` has `eu`.
    pub alias: Option<String>,
    pub settings: Settings,
    /// Of those that are read, the ones that are there and have to be worked out.
    pub unsaid: Vec<&'static str>,
}

/// Another root's state, read by `data "terraform_remote_state"`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteState {
    pub name: String,
    pub backend: Option<Backend>,
    /// `None` where it isn't said, or has to be worked out.
    pub workspace: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Module {
    pub name: String,
    pub source: String,
    pub version: Option<String>,
}

/// A provider as Terraform finds it: `hashicorp/aws`, with the registry's host in
/// front where one is said.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Address {
    pub host: Option<String>,
    pub namespace: String,
    pub kind: String,
}

impl Address {
    /// `aws`, `hashicorp/aws` or `registry.terraform.io/hashicorp/aws`.
    pub fn parse(source: &str) -> Option<Self> {
        let is_name = |part: &str| {
            let is_letter = |letter: char| letter.is_alphanumeric() || "-_.:".contains(letter);
            !part.is_empty() && part.len() <= 100 && part.chars().all(is_letter)
        };
        let source = source.to_lowercase();
        let parts: Vec<&str> = source.split('/').collect();
        let (host, namespace, kind) = match parts[..] {
            [kind] => (None, "hashicorp", kind),
            [namespace, kind] => (None, namespace, kind),
            [host, namespace, kind] => (Some(host), namespace, kind),
            _ => return None,
        };
        parts.iter().all(|part| is_name(part)).then(|| Self {
            host: host.map(str::to_owned),
            namespace: namespace.to_owned(),
            kind: kind.to_owned(),
        })
    }

    /// Of a provider that nothing says the source of.
    pub(crate) fn implied(name: &str) -> Option<Self> {
        match name {
            "terraform" => Self::parse("terraform.io/builtin/terraform"),
            _ => Self::parse(name).filter(|one| one.kind == name.to_lowercase()),
        }
    }

    /// As [`Self::is`], for two of which each may leave its host out.
    pub(crate) fn is_the_same(&self, other: &Self) -> bool {
        self.is(other) || other.is(self)
    }

    /// Whether `locked`, from the lock file, is this one. Which registry one
    /// without a host comes from depends on who asks, terraform or tofu.
    pub fn is(&self, locked: &Self) -> bool {
        (&self.namespace, &self.kind) == (&locked.namespace, &locked.kind)
            && self.host.as_ref().is_none_or(|host| Some(host) == locked.host.as_ref())
    }

    /// `terraform_data`'s, which is in terraform itself.
    pub fn is_builtin(&self) -> bool {
        self.host.as_deref() == Some("terraform.io") && self.namespace == "builtin"
    }
}

impl fmt::Display for Address {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        if let Some(host) = &self.host {
            write!(out, "{host}/")?;
        }
        write!(out, "{}/{}", self.namespace, self.kind)
    }
}

/// Whether Terraform reads a file of this name as configuration: not an editor's
/// own beside it, which begins with a dot or ends in `~`.
pub fn is_config(file: &str) -> bool {
    stem(file).is_some() && !file.starts_with('.')
}

/// Whether only OpenTofu reads it.
pub fn is_tofu(file: &str) -> bool {
    is_config(file) && (file.ends_with(".tofu") || file.ends_with(".tofu.json"))
}

/// The name without what makes it configuration.
fn stem(file: &str) -> Option<&str> {
    [".tf", ".tf.json", ".tofu", ".tofu.json"].iter().find_map(|end| file.strip_suffix(end))
}

/// `override.tf` and `net_override.tf` are read after all others, and what they
/// say is said instead.
fn is_override(file: &str) -> bool {
    stem(file).is_some_and(|stem| stem == "override" || stem.ends_with("_override"))
}

impl Config {
    /// `files` are a folder's, by name; those that aren't configuration are
    /// passed over.
    pub fn read<'t>(files: impl IntoIterator<Item = (&'t str, &'t [u8])>) -> Self {
        let files: BTreeMap<&str, &[u8]> =
            files.into_iter().filter(|(name, _)| is_config(name)).collect();
        // OpenTofu reads `net.tofu` instead of `net.tf`. Where there are any, it
        // is the one that reads this folder.
        let is_replaced = |name: &str| {
            let tofu = match name.strip_suffix(".tf.json") {
                Some(stem) => Some(format!("{stem}.tofu.json")),
                None => name.strip_suffix(".tf").map(|stem| format!("{stem}.tofu")),
            };
            tofu.is_some_and(|tofu| files.contains_key(&*tofu))
        };
        let mut files: Vec<_> = files.iter().filter(|(name, _)| !is_replaced(name)).collect();
        files.sort_by_key(|(name, _)| is_override(name));
        let mut config = Self::default();
        for (name, bytes) in files {
            if config.add(name, bytes).is_none() {
                config.unread.push((*name).to_owned());
            }
        }
        config
    }

    fn add(&mut self, name: &str, bytes: &[u8]) -> Option<()> {
        let text = std::str::from_utf8(bytes).ok()?;
        let body = match name.ends_with(".json") {
            true => {
                Body::from_json(Json::read(serde_json::from_str::<&RawValue>(text).ok()?).ok()?)
            }
            false => Body::read(text),
        };
        self.accounts.extend(accounts(text).map(str::to_owned));
        self.has_blocks |= !body.blocks.is_empty();
        let mut is_understood = !body.is_cut;
        for block in &body.blocks {
            is_understood &= self.add_block(block, is_override(name));
        }
        if !is_understood {
            self.half_read.push(name.to_owned());
        }
        Some(())
    }

    /// Whether all that is to be read of it was.
    fn add_block(&mut self, block: &Block, is_override: bool) -> bool {
        let label = block.labels.first().filter(|label| is_word(label));
        match (&*block.kind, label) {
            ("terraform", _) => return self.add_settings(&block.body, is_override),
            ("provider", Some(name)) => {
                self.providers.push(Provider::of(name, &block.body));
                return block.body.attribute("alias").is_none_or(|alias| alias.text().is_some());
            }
            ("resource", Some(kind)) => {
                self.types.insert(kind.to_string());
                self.has_provisioner |= block.body.blocks("provisioner").next().is_some();
            }
            ("removed", _) => {
                self.has_provisioner |= block.body.blocks("provisioner").next().is_some();
            }
            ("import", _) => {}
            ("data" | "ephemeral" | "action" | "list", Some(kind)) => {
                self.types.insert(format!("{}.{kind}", block.kind));
                if block.kind == "data" && kind == "terraform_remote_state" {
                    let name = block.labels.get(1).map(|name| &**name).unwrap_or_default();
                    self.remote_states.push(RemoteState::of(name, &block.body));
                }
            }
            // It may have one of its own to look at.
            ("check", _) => {
                let data = block.body.blocks("data");
                return data.fold(true, |all, block| all & self.add_block(block, is_override));
            }
            ("module", Some(name)) => {
                let module = Module::of(name, &block.body);
                self.modules.extend(module.clone());
                return module.is_some();
            }
            ("variable" | "output" | "locals" | "moved", _) => return true,
            _ => return false,
        }
        // `aws.eu`, once written as a text.
        let provider = match block.body.attribute("provider") {
            None => return true,
            Some(Expression::Name(name)) => *name,
            Some(Expression::Text(name)) => name,
            Some(_) => return false,
        };
        let name = provider.split('.').next().unwrap_or_default();
        self.chosen_providers.insert(name.to_owned());
        true
    }

    /// Whether all of the providers it names were understood.
    fn add_settings(&mut self, body: &Body, is_override: bool) -> bool {
        let mut is_understood = true;
        let version = body.attribute("required_version").and_then(Expression::text);
        if let Some(version) = version.map(str::trim).and_then(kept) {
            self.required_version = match self.required_version.take() {
                Some(before) if !is_override => Some(format!("{before}, {version}")),
                _ => Some(version),
            };
        }
        for block in &body.blocks {
            match (&*block.kind, block.labels.first()) {
                ("backend" | "state_store", Some(kind)) => {
                    self.backend = Some(Backend::of(kind, block));
                }
                ("cloud", _) => self.backend = Some(Backend::of("cloud", block)),
                ("required_providers", _) => is_understood &= self.add_required(block),
                _ => {}
            }
        }
        is_understood
    }

    fn add_required(&mut self, block: &Block) -> bool {
        let mut is_understood = true;
        for (name, value) in &block.body.attributes {
            // Only a version, or no source: one of HashiCorp's own, by its name.
            let source = value.fields().iter().find(|field| field.0 == "source");
            let source = source.map_or(Some(&**name), |field| field.1.text());
            match source.and_then(Address::parse).filter(|_| is_word(name)) {
                Some(address) => _ = self.required_providers.insert(name.to_string(), address),
                None => is_understood = false,
            }
        }
        is_understood
    }

    /// The names of every provider it takes, those too that are only in a type:
    /// `aws_s3_bucket` is `aws`'s.
    pub fn provider_names(&self) -> BTreeSet<&str> {
        let of_types = self.types.iter().map(|kind| {
            let kind = kind.split_once('.').map_or(&**kind, |(_, kind)| kind);
            kind.split_once('_').map_or(kind, |(name, _)| name)
        });
        let required = self.required_providers.keys().chain(&self.chosen_providers);
        let configured = self.providers.iter().map(|one| &*one.name);
        of_types.chain(required.map(String::as_str)).chain(configured).collect()
    }

    /// The required providers that `locked` hasn't got: `init` was not run since,
    /// or wrote no lock for them.
    pub fn unlocked(&self, locked: &[Locked]) -> Vec<&str> {
        let is_locked = |address: &Address| {
            address.is_builtin() || locked.iter().any(|one| address.is(&one.provider))
        };
        let missing = self.required_providers.iter().filter(|(_, address)| !is_locked(address));
        missing.map(|(name, _)| &**name).collect()
    }
}

/// What a name in Terraform's language may look like.
fn is_word(text: &str) -> bool {
    let is_letter = |letter: char| letter.is_alphanumeric() || letter == '_' || letter == '-';
    !text.is_empty() && text.len() <= 200 && text.chars().all(is_letter)
}

impl Provider {
    fn of(name: &str, body: &Body) -> Self {
        let (mut settings, mut unsaid) = (Settings::new(), Vec::new());
        let roles = body.blocks("assume_role").flat_map(|block| &block.body.attributes);
        for (name, value) in body.attributes.iter().chain(roles.filter(|one| one.0 == "role_arn")) {
            match setting(&PROVIDER_SETTINGS, name, value) {
                Some((name, value)) => _ = settings.insert(name, value),
                None => unsaid.extend(PROVIDER_SETTINGS.iter().find(|known| **known == name)),
            }
        }
        let alias = body.attribute("alias").and_then(Expression::text).map(str::to_owned);
        Self { name: name.to_owned(), alias, settings, unsaid }
    }
}

impl RemoteState {
    fn of(name: &str, body: &Body) -> Self {
        let name = name.to_owned();
        let text = |name| body.attribute(name).and_then(Expression::text);
        let config = body.attribute("config").map(Expression::fields).unwrap_or_default();
        Self {
            name,
            backend: text("backend").map(|kind| Backend::of_fields(kind, config)),
            workspace: text("workspace").and_then(kept),
        }
    }
}

impl Module {
    pub(crate) fn of(name: &str, body: &Body) -> Option<Self> {
        let text = |name| body.attribute(name).and_then(Expression::text);
        Some(Self {
            name: name.to_owned(),
            source: module_source(text("source")?)?,
            version: text("version").and_then(kept),
        })
    }
}

/// The account in each `arn:aws:service:region:123456789012:…` of `text`.
pub(crate) fn accounts(text: &str) -> impl Iterator<Item = &str> {
    text.match_indices("arn:aws").filter_map(|(at, _)| {
        let mut parts = text[at..].splitn(6, ':').skip(1);
        let (partition, service) = (parts.next()?, parts.next()?);
        let (region, account) = (parts.next()?, parts.next()?);
        parts.next()?;
        let is_plain = |part: &str| {
            part.len() <= 40
                && part.bytes().all(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'-'))
        };
        let is_account = account.len() == 12 && account.bytes().all(|byte| byte.is_ascii_digit());
        let is_arn = is_plain(partition) && !service.is_empty() && is_plain(service);
        (is_arn && is_plain(region) && is_account).then_some(account)
    })
}

/// A provider of `.terraform.lock.hcl`, with the version that is locked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Locked {
    pub provider: Address,
    pub version: Option<String>,
}

/// The providers of a lock file.
pub fn locked(text: &str) -> Vec<Locked> {
    let body = Body::read(text);
    let read = |block: &Block| {
        let version = block.body.attribute("version").and_then(Expression::text);
        Some(Locked {
            provider: Address::parse(block.labels.first()?).filter(|one| one.host.is_some())?,
            version: version.and_then(kept),
        })
    };
    body.blocks("provider").filter_map(read).collect()
}

/// A module that `init` put somewhere, from `.terraform/modules/modules.json`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    /// `net`, or `app.net` for one that a module calls.
    pub key: String,
    /// Its folder, from the root's.
    pub folder: String,
}

impl Installed {
    /// What its resources' addresses begin with: `module.app.module.net`.
    pub fn address(&self) -> String {
        let calls = self.key.split('.').map(|call| format!("module.{call}"));
        calls.collect::<Vec<_>>().join(".")
    }
}

/// Whether a manifest has nothing but what `init` writes, spelled as it does. Terraform's
/// own reader takes `dir` for `Dir`, so in another it may see what isn't read here.
pub(crate) fn is_as_written(manifest: &[u8]) -> bool {
    type Entry<'a> = BTreeMap<Cow<'a, str>, Cow<'a, str>>;
    let read = serde_json::from_slice::<BTreeMap<Cow<str>, Vec<Entry>>>(manifest);
    read.is_ok_and(|manifest| {
        let mut entries = manifest.values().flatten();
        let is_known = |name: &Cow<str>| ["Key", "Source", "Version", "Dir"].contains(&&**name);
        manifest.keys().all(|name| name == "Modules")
            && entries.all(|entry| {
                entry.keys().all(is_known) && entry.get("Dir").is_some_and(|dir| !dir.is_empty())
            })
    })
}

/// The modules `init` installed; the root's own entry isn't one.
pub fn installed(json: &[u8]) -> Result<Vec<Installed>, Error> {
    #[derive(Deserialize)]
    struct Manifest<'a> {
        #[serde(borrow, rename = "Modules")]
        modules: Vec<Entry<'a>>,
    }
    #[derive(Deserialize)]
    struct Entry<'a> {
        #[serde(borrow, rename = "Key")]
        key: Cow<'a, str>,
        #[serde(borrow, rename = "Dir")]
        folder: Cow<'a, str>,
    }
    let manifest: Manifest = serde_json::from_slice(json)?;
    let entries = manifest.modules.into_iter();
    let entries = entries.filter(|one| !one.key.is_empty() && !one.folder.is_empty());
    let read = |one: Entry| Installed { key: one.key.into(), folder: one.folder.into() };
    Ok(entries.map(read).collect())
}
