//! The rules of the workspace (docs/rust.md), read from its manifests and
//! Cargo.lock and checked by this crate's tests:
//!
//! - nothing under `core/` reaches a desktop crate or GPUI, however far down;
//! - every crate takes the shared package fields and lints;
//! - what two crates use has its one version in the root Cargo.toml.
//!
//! Cargo.lock, not `cargo metadata`: it holds the dependencies of every
//! platform, feature, test and build script at once, and needs no network.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::fs;
use std::path::Path;

use toml::{Table, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    /// `core/crates`: no interface.
    Core,
    /// `desktop/crates`: the app.
    Desktop,
}

#[derive(Debug)]
pub struct Crate {
    pub layer: Layer,
    pub name: String,
    pub manifest: Table,
}

impl Crate {
    pub fn parse(layer: Layer, manifest: &str) -> Result<Self, String> {
        let manifest: Table = manifest.parse().map_err(|error| format!("{error}"))?;
        let name = manifest
            .get("package")
            .and_then(|package| package.get("name"))
            .and_then(Value::as_str)
            .ok_or("a manifest without package.name")?
            .to_owned();
        Ok(Self { layer, name, manifest })
    }
}

/// What is wrong in the workspace at `root`, a sentence each.
pub fn check_workspace(root: &Path) -> Result<Vec<String>, String> {
    let read = |path: &Path| {
        fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))
    };
    let mut crates = Vec::new();
    for (layer, folder) in [(Layer::Core, "core/crates"), (Layer::Desktop, "desktop/crates")] {
        let folder = root.join(folder);
        let entries =
            fs::read_dir(&folder).map_err(|error| format!("{}: {error}", folder.display()))?;
        for entry in entries {
            let manifest = entry.map_err(|error| error.to_string())?.path().join("Cargo.toml");
            if manifest.exists() {
                let parsed = Crate::parse(layer, &read(&manifest)?)
                    .map_err(|error| format!("{}: {error}", manifest.display()))?;
                crates.push(parsed);
            }
        }
    }
    check(&crates, &read(&root.join("Cargo.toml"))?, &read(&root.join("Cargo.lock"))?)
}

/// The same over texts: the root manifest and the lock file.
pub fn check(crates: &[Crate], root: &str, lock: &str) -> Result<Vec<String>, String> {
    let root: Table = root.parse().map_err(|error| format!("Cargo.toml: {error}"))?;
    let lock: Table = lock.parse().map_err(|error| format!("Cargo.lock: {error}"))?;
    let mut problems = layers(crates, &lock)?;
    problems.extend(inherited(crates));
    problems.extend(versions(crates, &root));
    Ok(problems)
}

fn is_gpui(name: &str) -> bool {
    name == "gpui" || name.starts_with("gpui_") || name.starts_with("gpui-")
}

fn layers(crates: &[Crate], lock: &Table) -> Result<Vec<String>, String> {
    let desktop: BTreeSet<&str> =
        crates.iter().filter(|c| c.layer == Layer::Desktop).map(|c| c.name.as_str()).collect();
    let graph = Graph::read(lock)?;
    let mut problems = Vec::new();
    for core in crates.iter().filter(|c| c.layer == Layer::Core) {
        let Some(path) = graph.path(&core.name, |name| desktop.contains(name) || is_gpui(name))?
        else {
            continue;
        };
        problems.push(format!(
            "{} is a core crate and depends on the interface: {}",
            core.name,
            path.join(" → ")
        ));
    }
    Ok(problems)
}

/// Cargo.lock's packages, each with those it depends on.
struct Graph<'a> {
    names: Vec<&'a str>,
    edges: Vec<Vec<usize>>,
}

impl<'a> Graph<'a> {
    fn read(lock: &'a Table) -> Result<Self, String> {
        let packages =
            lock.get("package").and_then(Value::as_array).ok_or("Cargo.lock lists no packages")?;
        let text = |package: &'a Value, key| package.get(key).and_then(Value::as_str);
        let mut names = Vec::new();
        // A dependency is named as briefly as tells it apart: "name",
        // "name version" or "name version (source)".
        let mut index: HashMap<String, usize> = HashMap::new();
        for (at, package) in packages.iter().enumerate() {
            let name = text(package, "name").ok_or("a package without a name in Cargo.lock")?;
            let version = text(package, "version").unwrap_or_default();
            names.push(name);
            index.insert(name.to_owned(), at);
            index.insert(format!("{name} {version}"), at);
            if let Some(source) = text(package, "source") {
                index.insert(format!("{name} {version} ({source})"), at);
            }
        }
        let mut edges = Vec::new();
        for package in packages {
            let mut to = Vec::new();
            for dependency in
                package.get("dependencies").and_then(Value::as_array).into_iter().flatten()
            {
                let named = dependency.as_str().unwrap_or_default();
                to.push(*index.get(named).ok_or_else(|| format!("Cargo.lock lacks {named}"))?);
            }
            edges.push(to);
        }
        Ok(Self { names, edges })
    }

    /// The shortest way from a package to one that `wanted` names.
    fn path(
        &self,
        from: &str,
        wanted: impl Fn(&str) -> bool,
    ) -> Result<Option<Vec<&'a str>>, String> {
        let start = self
            .names
            .iter()
            .position(|name| *name == from)
            .ok_or_else(|| format!("{from} is not in Cargo.lock: build once"))?;
        let mut came: HashMap<usize, usize> = HashMap::from([(start, start)]);
        let mut queue = VecDeque::from([start]);
        while let Some(at) = queue.pop_front() {
            if at != start && wanted(self.names[at]) {
                let mut path = vec![self.names[at]];
                let mut step = at;
                while step != start {
                    step = came[&step];
                    path.push(self.names[step]);
                }
                path.reverse();
                return Ok(Some(path));
            }
            for &next in &self.edges[at] {
                if let std::collections::hash_map::Entry::Vacant(entry) = came.entry(next) {
                    entry.insert(at);
                    queue.push_back(next);
                }
            }
        }
        Ok(None)
    }
}

/// The root's lints and package fields hold only where a crate asks for them.
fn inherited(crates: &[Crate]) -> Vec<String> {
    let mut problems = Vec::new();
    for each in crates {
        let shared = |value: Option<&Value>| {
            value.and_then(|v| v.get("workspace")).and_then(Value::as_bool) == Some(true)
        };
        if !shared(each.manifest.get("lints")) {
            problems.push(format!("{} lacks `[lints] workspace = true`", each.name));
        }
        for field in ["version", "edition", "license", "publish"] {
            if !shared(each.manifest.get("package").and_then(|package| package.get(field))) {
                problems.push(format!("{} lacks `{field}.workspace = true`", each.name));
            }
        }
    }
    problems
}

fn versions(crates: &[Crate], root: &Table) -> Vec<String> {
    let shared = root
        .get("workspace")
        .and_then(|workspace| workspace.get("dependencies"))
        .and_then(Value::as_table);
    let shared: BTreeSet<&str> =
        shared.into_iter().flatten().map(|(key, value)| package_name(key, value)).collect();
    let mut problems = Vec::new();
    let mut own: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for each in crates {
        for (key, value) in dependencies(&each.manifest) {
            let name = package_name(key, value);
            // Another crate of ours, by its path, has no version; one taken
            // from the root says so.
            if value.get("path").is_some() || value.get("workspace").is_some() {
                continue;
            }
            if shared.contains(name) {
                problems.push(format!(
                    "{} gives {name} a version of its own: `{name}.workspace = true`",
                    each.name
                ));
            } else {
                own.entry(name).or_default().insert(&each.name);
            }
        }
    }
    for (name, users) in own {
        if users.len() > 1 {
            let users: Vec<_> = users.into_iter().collect();
            problems.push(format!(
                "{name} is used by {}: its version goes in the root Cargo.toml",
                users.join(" and ")
            ));
        }
    }
    problems
}

/// A renamed dependency's real name.
fn package_name<'a>(key: &'a str, value: &'a Value) -> &'a str {
    value.get("package").and_then(Value::as_str).unwrap_or(key)
}

/// A manifest's dependencies: the crate's, its tests' and build script's, and
/// each platform's.
fn dependencies(manifest: &Table) -> impl Iterator<Item = (&String, &Value)> {
    let platforms = manifest
        .get("target")
        .and_then(Value::as_table)
        .into_iter()
        .flat_map(|targets| targets.values().filter_map(Value::as_table));
    std::iter::once(manifest).chain(platforms).flat_map(|table| {
        ["dependencies", "dev-dependencies", "build-dependencies"]
            .into_iter()
            .filter_map(|kind| table.get(kind).and_then(Value::as_table))
            .flatten()
    })
}
