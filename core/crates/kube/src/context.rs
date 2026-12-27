//! The contexts of all kubeconfigs together, as `kubectl` puts them together,
//! each with what a person set for it.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::kubeconfig::{Auth, Kubeconfig};
use crate::settings::{Class, ContextSettings};

/// A context, with its cluster and its user looked up.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Context {
    pub name: String,
    pub cluster: String,
    /// The cluster's address, without a password in it; `None` when no file
    /// knows the cluster.
    pub server: Option<String>,
    pub user: String,
    /// `None` when no file knows the user.
    pub auth: Option<Auth>,
    /// The one its file names.
    pub namespace: Option<String>,
    /// The file that names it.
    pub file: PathBuf,
    pub settings: ContextSettings,
    /// All that were read with it, which is what `kubectl` is to read.
    files: Arc<[PathBuf]>,
}

/// Every context there is. They come from [`Kubeconfigs`](crate::Kubeconfigs)
/// and from nowhere else, so whoever has one has it from a file this run may
/// read, and that is all it takes to reach a cluster.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Contexts {
    contexts: Vec<Context>,
    current: Option<String>,
}

/// What a group of contexts has in common.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Heading {
    Pinned,
    Of(Class),
}

/// The contexts as a list shows them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Groups<'a> {
    pub groups: Vec<(Heading, Vec<&'a Context>)>,
    /// How many a person hid, shown or not.
    pub hidden: usize,
}

/// What the programs that run a cluster on this computer call its context.
const LOCAL: &[&str] = &["docker-desktop", "orbstack", "minikube", "rancher-desktop", "colima"];
const LOCAL_BEGINS: &[&str] = &["kind-", "k3d-"];

impl Context {
    pub fn class(&self) -> Class {
        self.settings.class.unwrap_or_else(|| {
            let is_local = LOCAL.contains(&&*self.name)
                || LOCAL_BEGINS.iter().any(|begins| self.name.starts_with(begins));
            if is_local { Class::Local } else { Class::Remote }
        })
    }

    pub fn is_production(&self) -> bool {
        self.class() == Class::Production
    }

    /// Whether anything may be changed there. Nothing but its settings says no.
    pub fn is_writable(&self) -> bool {
        self.settings.writable != Some(false)
    }

    /// What it is called where people read it.
    pub fn title(&self) -> &str {
        self.settings.display_name.as_deref().unwrap_or(&self.name)
    }

    /// The namespace to begin with.
    pub fn opens_in(&self) -> Option<&str> {
        self.settings.default_namespace.as_deref().or(self.namespace.as_deref())
    }

    /// The files it and all others come from, in their order: what `KUBECONFIG` is
    /// to name for a `kubectl` that is started for it.
    pub fn files(&self) -> impl Iterator<Item = &Path> {
        self.files.iter().map(PathBuf::as_path)
    }

    /// Whether it leads where `other` does, as the same user. One that doesn't is
    /// another cluster under an old name: nothing that was read there holds here.
    pub fn is_same_way(&self, other: &Self) -> bool {
        (&self.server, &self.cluster, &self.user, &self.auth)
            == (&other.server, &other.cluster, &other.user, &other.auth)
    }
}

impl Contexts {
    /// Of several files the first that names a context, a cluster or a user
    /// counts, and the first that names a current context: `kubectl`'s rule.
    pub(crate) fn of(
        files: &[(PathBuf, Arc<Kubeconfig>)],
        settings: &BTreeMap<String, ContextSettings>,
    ) -> Self {
        let mut clusters = HashMap::new();
        let mut users = HashMap::new();
        for (_, file) in files {
            for (name, server) in &file.clusters {
                clusters.entry(name).or_insert(server);
            }
            for (name, auth) in &file.users {
                users.entry(name).or_insert(auth);
            }
        }
        // One that names nothing may be no kubeconfig at all, and a single file it
        // can't read stops `kubectl` for all of them.
        let read = files.iter().filter(|(_, file)| **file != Kubeconfig::default());
        let read: Arc<[PathBuf]> = read.map(|(path, _)| path.clone()).collect();
        let mut names = HashSet::new();
        let mut contexts = Vec::new();
        for (path, file) in files {
            for (name, entry) in &file.contexts {
                if !names.insert(name) {
                    continue;
                }
                contexts.push(Context {
                    name: name.clone(),
                    cluster: entry.cluster.clone(),
                    server: clusters.get(&entry.cluster).copied().cloned().flatten(),
                    user: entry.user.clone(),
                    auth: users.get(&entry.user).copied().cloned(),
                    namespace: entry.namespace.clone(),
                    file: path.clone(),
                    settings: settings.get(name).cloned().unwrap_or_default(),
                    files: read.clone(),
                });
            }
        }
        Self { contexts, current: files.iter().find_map(|(_, file)| file.current.clone()) }
    }

    pub fn iter(&self) -> std::slice::Iter<'_, Context> {
        self.contexts.iter()
    }

    pub fn is_empty(&self) -> bool {
        self.contexts.is_empty()
    }

    pub fn get(&self, name: &str) -> Option<&Context> {
        self.contexts.iter().find(|context| context.name == name)
    }

    /// The one `kubectl` uses when it is told none. Overterm never changes it, and
    /// never leaves it to `kubectl` which one is meant.
    pub fn current(&self) -> Option<&Context> {
        self.get(self.current.as_deref()?)
    }

    /// The one to show first: that which is shown, else the one a person looked at
    /// last, else the first they pinned, else `kubectl`'s own, else any.
    pub fn first<'a>(
        &'a self,
        shown: Option<&str>,
        last: Option<&str>,
        pinned: &[String],
    ) -> Option<&'a Context> {
        let wanted = shown.into_iter().chain(last).chain(pinned.iter().map(|name| &**name));
        wanted.chain(self.current.as_deref()).find_map(|name| self.get(name)).or(self.iter().next())
    }

    /// The pinned ones first, in the order they were pinned in, then the rest by
    /// their class. One that a person hid is left out, unless they ask for it or
    /// look at it.
    pub fn groups(&self, pinned: &[String], shown: Option<&str>, all: bool) -> Groups<'_> {
        let is_shown =
            |context: &Context| !context.settings.is_hidden || all || shown == Some(&context.name);
        let mut names = HashSet::new();
        let pinned: Vec<_> = pinned
            .iter()
            .filter(|name| names.insert(name.as_str()))
            .filter_map(|name| self.get(name))
            .filter(|context| is_shown(context))
            .collect();
        let mut groups = vec![(Heading::Pinned, pinned)];
        for class in [Class::Production, Class::Remote, Class::Local] {
            let of_class = self.iter().filter(|context| {
                context.class() == class && !names.contains(&*context.name) && is_shown(context)
            });
            groups.push((Heading::Of(class), of_class.collect()));
        }
        groups.retain(|(_, contexts)| !contexts.is_empty());
        let hidden = self.iter().filter(|context| context.settings.is_hidden).count();
        Groups { groups, hidden }
    }
}

impl<'a> IntoIterator for &'a Contexts {
    type Item = &'a Context;
    type IntoIter = std::slice::Iter<'a, Context>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}
