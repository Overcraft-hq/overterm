//! What `terraform test` would do in a folder, known before it does. A test makes real
//! things with real providers, takes them away again, and runs whatever the code runs. One
//! whose every provider is mocked only looks at the code.
//!
//! **What can't be told counts as real**: a file that wasn't read or not understood to its
//! end, a module that is elsewhere. And what is read is what terraform would load, not what
//! the code seems to call: `init` wrote down where each module is.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::config::{self, Address, Config};
use crate::hcl::{Body, Expression};
use crate::said::escaped;

/// The tests of a folder.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tests {
    pub files: Vec<TestFile>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TestFile {
    /// From the folder, with `/` on every system: `tests/net.tftest.hcl`.
    pub path: String,
    /// Empty where it only looks at the code.
    pub reaches: BTreeSet<Reach>,
}

/// What a test does or may do besides looking at the code.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Reach {
    /// A provider that isn't mocked, as the code names it: `aws`, `aws.eu`.
    Provider(String),
    /// A provisioner runs a program on this computer, on a mocked resource too.
    Provisioner,
    /// Another root's state, by the name it has in the code.
    State(String),
    /// Where a run keeps its own state.
    Backend(String),
    /// It couldn't be read, by its path from the folder.
    Unread(String),
}

impl Tests {
    /// All that any of them does.
    pub fn reaches(&self) -> BTreeSet<Reach> {
        self.files.iter().flat_map(|file| &file.reaches).cloned().collect()
    }
}

impl fmt::Display for Reach {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Provider(name) => write!(out, "the provider {} isn't mocked", escaped(name)),
            Self::Provisioner => out.write_str("a provisioner runs a program on this computer"),
            Self::State(name) => {
                write!(out, "the state of another root is read: {}", escaped(name))
            }
            Self::Backend(kind) => write!(out, "a run keeps its state in {}", escaped(kind)),
            Self::Unread(path) => write!(out, "{} couldn't be read", escaped(path)),
        }
    }
}

/// Whether terraform takes a file of this name for a test, or tofu does.
pub(crate) fn is_test(file: &str) -> bool {
    stem(file).is_some()
}

fn stem(file: &str) -> Option<&str> {
    let ends = [".tftest.hcl", ".tftest.json", ".tofutest.hcl", ".tofutest.json"];
    ends.iter().find_map(|end| file.strip_suffix(end))
}

/// The code of one folder, each file read by itself: which of `net.tf` and `net.tofu`
/// counts depends on who reads them.
#[derive(Default)]
pub(crate) struct Code {
    pub(crate) files: Vec<Config>,
    pub(crate) unread: Vec<String>,
}

/// A folder that a module is in, and the names of those that are: `net`, `app.net`, and
/// `test.tests.net.setup` for that of the run `setup` in `tests/net.tftest.hcl`.
pub(crate) struct Module {
    pub(crate) keys: Vec<String>,
    pub(crate) code: Code,
}

/// A provider's name in the code, and which of several: `aws.eu` has `eu`.
type Name<'t> = (&'t str, Option<&'t str>);

fn parted(name: &str) -> Name<'_> {
    name.split_once('.').map_or((name, None), |(name, alias)| (name, Some(alias)))
}

fn said((name, alias): Name) -> String {
    alias.map_or_else(|| name.to_owned(), |alias| format!("{name}.{alias}"))
}

/// Of a block that isn't one of these nobody knows what it does.
const IN_A_RUN: [&str; 9] = [
    "assert",
    "backend",
    "module",
    "override_data",
    "override_module",
    "override_resource",
    "plan_options",
    "state_store",
    "variables",
];

/// The modules that the runs of a test file call, in place of the root's code. `None` where
/// not all of it is understood.
pub(crate) fn modules(text: &str) -> Option<Vec<config::Module>> {
    let body = Body::read(text);
    if body.is_cut {
        return None;
    }
    let called = body.blocks("run").flat_map(|run| run.body.blocks("module"));
    called.map(|module| config::Module::of("", &module.body)).collect()
}

/// What one test file says of its own.
#[derive(Default)]
struct Says<'t> {
    /// In every run.
    mocked: BTreeSet<Name<'t>>,
    /// Data sources that have a made-up answer in every run.
    overridden: BTreeSet<&'t str>,
    reaches: BTreeSet<Reach>,
}

impl<'t> Says<'t> {
    /// `None` where not all of it is understood.
    fn read(body: &'t Body<'t>) -> Option<Self> {
        if body.is_cut {
            return None;
        }
        let mut says = Self::default();
        let mut runs = Vec::new();
        for block in &body.blocks {
            match &*block.kind {
                "mock_provider" | "provider" => {
                    let name = block.labels.first()?;
                    let alias = block.body.attribute("alias").map(Expression::text);
                    let name = match alias {
                        None => (&**name, None),
                        Some(alias) => (&**name, Some(alias?)),
                    };
                    // How many mocks tofu makes of one with this can't be told.
                    let is_mock =
                        block.kind == "mock_provider" && block.body.attribute("for_each").is_none();
                    match is_mock {
                        true => _ = says.mocked.insert(name),
                        false => _ = says.reaches.insert(Reach::Provider(said(name))),
                    }
                }
                "override_data" => {
                    if let Some(Expression::Name(target)) = block.body.attribute("target") {
                        says.overridden.insert(target);
                    }
                }
                "run" => {
                    if !block.body.blocks.iter().all(|block| IN_A_RUN.contains(&&*block.kind)) {
                        return None;
                    }
                    let stores = ["backend", "state_store"];
                    let stores = stores.into_iter().flat_map(|kind| block.body.blocks(kind));
                    says.reaches.extend(stores.map(|store| {
                        Reach::Backend(store.labels.first().cloned().unwrap_or_default().into())
                    }));
                    runs.push(block.body.attribute("providers"));
                }
                "test" | "variables" | "override_module" | "override_resource" => {}
                _ => return None,
            }
        }
        // A run that names its providers has no other of the file's.
        let of_run = |providers: Option<&'t Expression<'t>>| match providers {
            None => says.mocked.clone(),
            Some(Expression::Object(fields)) => {
                let fields = fields.iter().filter(|(_, value)| {
                    let Expression::Name(value) = value else { return false };
                    says.mocked.contains(&parted(value))
                });
                fields.map(|(name, _)| (&**name, None)).collect()
            }
            Some(_) => BTreeSet::new(),
        };
        let of_all = runs.into_iter().map(of_run).reduce(|all, one| &all & &one);
        says.mocked = of_all.unwrap_or(says.mocked);
        Some(says)
    }
}

/// What the test file at `path` reaches, of all there are at `paths`. `text` is `None`
/// where it couldn't be read.
pub(crate) fn reaches(
    path: &str,
    text: Option<&str>,
    paths: &[String],
    root: &Code,
    modules: &[Module],
) -> BTreeSet<Reach> {
    let body = text.map(Body::read);
    let Some(says) = body.as_ref().and_then(Says::read) else {
        return [Reach::Unread(path.to_owned())].into();
    };
    let Says { mocked, overridden, mut reaches } = says;
    // Those of another test file's runs aren't loaded for this one. Where the root has a
    // module called `test` they can't be told from its own.
    let begins = |path: &str| {
        stem(path).map_or_else(String::new, |stem| format!("test.{}.", stem.replace('/', ".")))
    };
    let own = begins(path);
    let others: Vec<String> = paths.iter().map(|path| begins(path)).collect();
    let is_ambiguous = root.files.iter().flat_map(|it| &it.modules).any(|it| it.name == "test");
    let is_loaded = |key: &String| {
        is_ambiguous
            || key.starts_with(&own)
            || !others.iter().any(|other| key.starts_with(&**other))
    };
    let modules = modules.iter().filter(|module| module.keys.iter().any(is_loaded));

    // What the tests call `aws` is what the root calls so.
    let of_root = |name: &str| {
        let mut required = root.files.iter().flat_map(|file| &file.required_providers);
        let required = required.find(|one| one.0 == name).map(|one| one.1.clone());
        required.or_else(|| Address::implied(name))
    };
    let mocks = mocked.iter().filter_map(|&(name, _)| Some((name, of_root(name)?)));
    let mut addresses: BTreeMap<&str, Address> = mocks.collect();
    for (code, is_root) in [(root, true)].into_iter().chain(modules.map(|it| (&it.code, false))) {
        reaches.extend(code.unread.iter().cloned().map(Reach::Unread));
        let required = || code.files.iter().flat_map(|file| &file.required_providers);
        for file in &code.files {
            for name in file.provider_names() {
                let mut addresses_here = required().filter(|one| one.0 == name).map(|one| one.1);
                let address = addresses_here.next().cloned().or_else(|| Address::implied(name));
                let Some(address) = address else {
                    reaches.insert(Reach::Provider(name.to_owned()));
                    continue;
                };
                // One name for two providers: which of them is mocked can't be told.
                let first = addresses.entry(name).or_insert_with(|| address.clone());
                let is_one = first.is_the_same(&address)
                    && addresses_here.all(|other| other.is_the_same(&address));
                if !is_one || !(address.is_builtin() || mocked.contains(&(name, None))) {
                    reaches.insert(Reach::Provider(name.to_owned()));
                }
            }
            for provider in &file.providers {
                // The tests' providers take the place of the root's, by name and alias, and
                // of no module's.
                let name = (&*provider.name, provider.alias.as_deref());
                let is_builtin = addresses.get(name.0).is_some_and(Address::is_builtin);
                if !is_builtin && !(is_root && mocked.contains(&name)) {
                    reaches.insert(Reach::Provider(said(name)));
                }
            }
            if file.has_provisioner {
                reaches.insert(Reach::Provisioner);
            }
            for state in &file.remote_states {
                let target = format!("data.terraform_remote_state.{}", state.name);
                if !(is_root && overridden.contains(&*target)) {
                    reaches.insert(Reach::State(state.name.clone()));
                }
            }
        }
    }
    reaches
}
