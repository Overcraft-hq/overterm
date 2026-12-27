//! What an init of a root gets from elsewhere, read before anybody says yes to it: the
//! providers, which are programs, and the modules, which are code that a plan runs.
//!
//! **The lock file holds the providers and no module**: one of a branch is other code
//! tomorrow, with the same lock file. So each module is said with where it comes from, and
//! what may change it.
//!
//! **What can't be told is said** ([`Fetches::unread`]). And a module from elsewhere may
//! take others, and providers, that nobody knows of before it is there.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::config::{Address, Locked, Module};
use crate::said::{SHORT, cut, escaped};
use crate::testing::Code;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Fetches {
    /// With the version that is locked. `None`: the lock file hasn't got it.
    pub providers: BTreeMap<Address, Option<String>>,
    pub modules: BTreeSet<Fetched>,
    pub has_lock: bool,
    /// Files and folders that may name more, by their paths.
    pub unread: BTreeSet<String>,
}

/// A module that is in no folder of the checkout.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Fetched {
    pub source: String,
    pub version: Option<String>,
    pub loose: Option<Loose>,
}

/// Why it may be another one the next time, or on its way.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Loose {
    PlainHttp,
    Branch(String),
    /// Of no registry, and no version is asked for.
    NoRef,
    NoVersion,
    Inexact(String),
}

impl Fetches {
    pub(crate) fn add(&mut self, code: &Code, locked: &[Locked]) {
        self.unread.extend(code.unread.iter().cloned());
        let required = |name: &str| {
            let mut all = code.files.iter().flat_map(|file| &file.required_providers);
            all.find(|one| one.0 == name).map(|one| one.1.clone())
        };
        for name in code.files.iter().flat_map(|file| file.provider_names()) {
            let Some(address) = required(name).or_else(|| Address::implied(name)) else {
                self.unread.insert(format!("the provider {name}"));
                continue;
            };
            if address.is_builtin() {
                continue;
            }
            let lock = locked.iter().find(|one| address.is(&one.provider));
            let version = lock.map(|one| one.version.clone().unwrap_or_default());
            self.providers.insert(address, version);
        }
        for module in code.files.iter().flat_map(|file| &file.modules) {
            self.add_module(module);
        }
    }

    pub(crate) fn add_module(&mut self, module: &Module) {
        if is_path(&module.source) {
            return;
        }
        self.modules.insert(Fetched {
            source: module.source.clone(),
            version: module.version.clone(),
            loose: loose(&module.source, module.version.as_deref()),
        });
    }

    pub fn is_nothing(&self) -> bool {
        self.providers.is_empty() && self.modules.is_empty() && self.unread.is_empty()
    }

    /// Why the person is asked before an init of this, though they have run one of `known`:
    /// a new worktree's, beside the checkout it was made from. What is new to them is a
    /// program that they haven't said yes to, and a module of no registry comes by git,
    /// perhaps with their keys. `None`: all of it is fixed, and known.
    pub fn is_new_beside(&self, known: &Self) -> Option<String> {
        let shown = |text: &str| cut(&escaped(text), SHORT).into_owned();
        if let Some(one) = self.unread.first() {
            return Some(format!("{} couldn't be read", shown(one)));
        }
        if let Some(name) = self.unlocked().next() {
            return Some(format!("its lock file has no {}", shown(&name.to_string())));
        }
        for module in &self.modules {
            let source = shown(&module.source);
            if let Some(loose) = &module.loose {
                return Some(format!("the module {source} has {loose}"));
            }
            if !is_registrys(&module.source) {
                return Some(format!("the module {source} comes from outside the registry"));
            }
            if !known.modules.contains(module) {
                return Some(format!("the module {source} is another than in the main checkout"));
            }
        }
        let new = self.providers.iter().find(|(name, version)| {
            version.as_ref().is_none_or(|it| it.is_empty())
                || known.providers.get(name) != Some(*version)
        })?;
        let name = shown(&new.0.to_string());
        Some(format!("the provider {name} is another than in the main checkout"))
    }

    /// The providers that an init which leaves the lock file as it is refuses.
    pub fn unlocked(&self) -> impl Iterator<Item = &Address> {
        self.providers.iter().filter(|it| it.1.is_none()).map(|it| it.0)
    }

    /// For a question, a line each, what may be another thing first.
    pub fn lines(&self) -> Vec<String> {
        /// So many of each are named.
        const NAMED: usize = 20;
        let listed = |mut all: Vec<String>, what: &str| {
            let more = all.len().saturating_sub(NAMED);
            all.truncate(NAMED);
            if more > 0 {
                all.push(format!("and {more} more {what}"));
            }
            all
        };
        let shown = |text: &str| cut(&escaped(text), SHORT).into_owned();
        let (loose, exact): (Vec<_>, Vec<_>) =
            self.modules.iter().partition(|it| it.loose.is_some());
        let modules = loose.into_iter().chain(exact).map(|it| {
            let version = it.version.as_deref().map(|it| format!(" {}", shown(it)));
            let loose = it.loose.as_ref().map(|it| format!(" — {it}"));
            let source = shown(&it.source);
            let (version, loose) = (version.unwrap_or_default(), loose.unwrap_or_default());
            format!("the module {source}{version}{loose}")
        });
        let providers = self.providers.iter().filter_map(|(address, version)| {
            let space = if version.as_ref()?.is_empty() { "" } else { " " };
            let version = shown(version.as_ref()?);
            Some(format!("the provider {}{space}{version}", shown(&address.to_string())))
        });
        let unread = self
            .unread
            .iter()
            .map(|it| format!("{} couldn't be read: what it takes isn't known", shown(it)));
        let mut lines = listed(modules.collect(), "modules");
        lines.extend(listed(unread.collect(), "that couldn't be read"));
        lines.extend(listed(providers.collect(), "providers"));
        lines
    }

    /// Why an init that leaves the lock file as it is won't go through, and what to do.
    pub fn refused_by_the_lock(&self) -> Option<String> {
        const NAMED: usize = 5;
        const THEN: &str = "Run terraform init in a terminal, and look at what it writes there.";
        if self.providers.is_empty() {
            return None;
        }
        if !self.has_lock {
            return Some(format!(
                "There is no lock file yet (.terraform.lock.hcl), and this init writes none. {THEN}"
            ));
        }
        let mut names: Vec<_> =
            self.unlocked().map(|it| escaped(&it.to_string()).into_owned()).collect();
        let more = names.len().saturating_sub(NAMED);
        names.truncate(NAMED);
        if more > 0 {
            names.push(format!("{more} more"));
        }
        (!names.is_empty()).then(|| {
            format!(
                "The lock file has no {}, and this init leaves it as it is. {THEN}",
                names.join(", ")
            )
        })
    }
}

impl fmt::Display for Loose {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::PlainHttp => out.write_str("over plain HTTP: anybody on the way can change it"),
            Self::Branch(name) => {
                let name = escaped(name);
                write!(out, "a branch ({name}): it changes under the same lock file")
            }
            Self::NoRef => out.write_str("no version: whatever is there when init runs"),
            Self::NoVersion => out.write_str("no version: the newest there is"),
            Self::Inexact(version) => {
                write!(out, "{} is no exact version: the newest that fits", escaped(version))
            }
        }
    }
}

pub(crate) fn is_path(source: &str) -> bool {
    source.starts_with("./") || source.starts_with("../")
}

fn loose(source: &str, version: Option<&str>) -> Option<Loose> {
    let lower = source.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.contains("::http://") {
        return Some(Loose::PlainHttp);
    }
    let (place, query) = source.split_once('?').unwrap_or((source, ""));
    let asked = |names: &[&str]| {
        let mut pairs = query.split('&').filter_map(|pair| pair.split_once('='));
        pairs.find(|(name, _)| names.contains(name)).map(|(_, value)| value)
    };
    if let Some(revision) = asked(&["ref", "rev"]) {
        return (!is_fixed(revision)).then(|| Loose::Branch(revision.to_owned()));
    }
    // What is there by then is this, or it is refused.
    if asked(&["checksum"]).is_some() {
        return None;
    }
    if !is_registrys(place) {
        return Some(Loose::NoRef);
    }
    match version {
        None => Some(Loose::NoVersion),
        Some(version) if is_exact(version) => None,
        Some(version) => Some(Loose::Inexact(version.to_owned())),
    }
}

/// A tag, `v1.2.0`, or a commit's whole name. A tag can be moved, and isn't by custom.
fn is_fixed(revision: &str) -> bool {
    let is_commit = revision.len() == 40 && revision.bytes().all(|it| it.is_ascii_hexdigit());
    let numbers = revision.strip_prefix('v').unwrap_or(revision);
    let is_number = |it: &str| !it.is_empty() && it.bytes().all(|it| it.is_ascii_digit());
    is_commit || numbers.split('.').all(is_number)
}

/// `namespace/name/provider`, a host in front of it or none, and a folder in it or none.
fn is_registrys(place: &str) -> bool {
    /// Terraform takes these for git's.
    const GITS: [&str; 2] = ["github.com/", "bitbucket.org/"];
    if place.contains("::") || place.contains("://") || GITS.iter().any(|it| place.starts_with(it))
    {
        return false;
    }
    let parts: Vec<&str> = place.split("//").next().unwrap_or_default().split('/').collect();
    let is_name = |part: &&str| {
        let is_letter = |it: u8| it.is_ascii_alphanumeric() || it == b'-' || it == b'_';
        !part.is_empty() && part.bytes().all(is_letter)
    };
    match &parts[..] {
        names @ [_, _, _] => names.iter().all(is_name),
        [host, names @ ..] => names.len() == 3 && host.contains('.') && names.iter().all(is_name),
        [] => false,
    }
}

/// `1.2.0`, or `= 1.2.0`.
fn is_exact(version: &str) -> bool {
    let version = version.trim().trim_start_matches('=').trim();
    version.split('.').count() >= 3
        && version.starts_with(|it: char| it.is_ascii_digit())
        && !version.contains(|it: char| it.is_whitespace() || ",~<>=!".contains(it))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_module_is_fixed_or_it_is_said_what_may_change() {
        const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";
        let of_commit = format!("git::https://git.acme.test/net.git?ref={COMMIT}");
        for (source, version) in [
            ("terraform-aws-modules/vpc/aws", Some("5.1.2")),
            ("terraform-aws-modules/vpc/aws//modules/endpoints", Some("= 5.1.2")),
            ("app.terraform.io/acme/net/aws", Some("1.0.0-beta1")),
            ("git::https://git.acme.test/net.git?ref=v1.2.0", None),
            ("github.com/acme/net?depth=1&ref=2.0", None),
            ("https://acme.test/net.zip?checksum=sha256:00", None),
            (&of_commit, None),
        ] {
            assert_eq!(loose(source, version), None, "{source}");
        }
        for (source, version, why) in [
            ("http://acme.test/net.zip", None, Loose::PlainHttp),
            ("git::http://acme.test/net.git?ref=v1.0.0", None, Loose::PlainHttp),
            ("github.com/acme/net?ref=main", None, Loose::Branch("main".into())),
            ("github.com/acme/net?ref=v1.x", None, Loose::Branch("v1.x".into())),
            ("github.com/acme/net", None, Loose::NoRef),
            ("git@github.com:acme/net.git", None, Loose::NoRef),
            ("s3::https://s3.acme.test/net.zip", None, Loose::NoRef),
            ("/opt/modules/net", None, Loose::NoRef),
            ("acme/net/aws", None, Loose::NoVersion),
            ("acme/net/aws", Some("~> 1.2.0"), Loose::Inexact("~> 1.2.0".into())),
            ("acme/net/aws", Some("1.2"), Loose::Inexact("1.2".into())),
            ("acme/net/aws", Some("1.2.0, 1.2.1"), Loose::Inexact("1.2.0, 1.2.1".into())),
        ] {
            assert_eq!(loose(source, version), Some(why), "{source} {version:?}");
        }
    }
}
