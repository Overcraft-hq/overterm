//! Which folders of a checkout Terraform is run in, and which are only called by
//! others. By the files' names and what they say: a guess, and nothing of it says
//! what may be harmed there.

use std::collections::{BTreeMap, BTreeSet};

use crate::config::{Config, is_config};
use crate::hcl::Body;

/// What `git` is given to list a checkout's files with, those that nobody added
/// yet too, and none that are ignored: `.terraform` stays out by that.
pub const LIST: [&str; 17] = [
    "ls-files",
    "-z",
    "--cached",
    "--others",
    "--exclude-standard",
    "--",
    "*.tf",
    "*.tf.json",
    "*.tofu",
    "*.tofu.json",
    "*.tfvars",
    "*.tfvars.json",
    "*terragrunt.hcl",
    "*root.hcl",
    "*.terraform.lock.hcl",
    "*.tftest.hcl",
    "*.tftest.json",
];

const MOST_FILES: usize = 20_000;
const MOST_FOLDERS: usize = 2_000;

/// Whether a file of this name is one of those [`LIST`] asks for.
pub fn is_terraforms(name: &str) -> bool {
    let ends = LIST[6..].iter().filter_map(|pattern| pattern.strip_prefix('*'));
    ends.into_iter().any(|end| name.ends_with(end))
}

/// Terraform's files of a checkout, by folder. Folders are from its top, `/`
/// between them, `""` the top itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listing {
    pub folders: BTreeMap<String, Vec<String>>,
    /// There are more than were taken: that something isn't here says nothing.
    pub is_cut: bool,
}

impl Listing {
    /// From what `git` answers to [`LIST`], all of it.
    pub fn read(answer: &[u8]) -> Self {
        let mut listing = Self::default();
        let paths = answer.split(|byte| *byte == 0).filter(|path| !path.is_empty());
        for path in paths {
            match std::str::from_utf8(path) {
                Ok(path) => listing.add(path),
                Err(_) => listing.is_cut = true,
            }
        }
        listing.finish()
    }

    /// From paths that were found some other way.
    pub fn of<'p>(paths: impl IntoIterator<Item = &'p str>, is_cut: bool) -> Self {
        let mut listing = Self { folders: BTreeMap::new(), is_cut };
        paths.into_iter().for_each(|path| listing.add(path));
        listing.finish()
    }

    /// With `paths` of Terraform's that aren't here, as another commit has them: a root that it
    /// adds is one, of which nothing can be read.
    #[must_use]
    pub fn with<'p>(mut self, paths: impl IntoIterator<Item = &'p str>) -> Self {
        let name = |path: &'p str| path.rsplit('/').next().unwrap_or(path);
        let ours = paths.into_iter().filter(|path| is_terraforms(name(path)));
        ours.for_each(|path| self.add(path));
        self.finish()
    }

    fn add(&mut self, path: &str) {
        let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
        if !is_passed(folder) {
            self.folders.entry(folder.to_owned()).or_default().push(name.to_owned());
        }
    }

    fn finish(mut self) -> Self {
        // One in a conflict is listed once for each side.
        let mut left = MOST_FILES;
        for files in self.folders.values_mut() {
            files.sort();
            files.dedup();
            self.is_cut |= files.len() > left;
            files.truncate(left);
            left -= files.len();
        }
        self.is_cut |= self.folders.len() > MOST_FOLDERS;
        self.folders = self.folders.into_iter().take(MOST_FOLDERS).collect();
        self.folders.retain(|_, files| !files.is_empty());
        self
    }
}

/// Whether a folder has what `init`, Terragrunt or a package manager copied.
pub(crate) fn is_passed(folder: &str) -> bool {
    let passed = [".terraform", ".terragrunt-cache", "node_modules", ".git"];
    folder.split('/').any(|part| passed.contains(&part))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Where terraform is run, with a state.
    Root,
    /// What another folder calls, or what is under `modules`.
    Module,
    /// Under `examples` or `tests`.
    Example,
    /// `terragrunt.hcl` with a source: run by terragrunt.
    Unit,
    /// Terragrunt's own settings.
    Settings,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folder {
    /// From the checkout's top; `""` is the top.
    pub path: String,
    pub kind: Kind,
    pub files: Vec<String>,
}

impl Folder {
    pub fn has_lock(&self) -> bool {
        self.files.iter().any(|file| file == ".terraform.lock.hcl")
    }

    pub fn has_tests(&self) -> bool {
        self.files
            .iter()
            .any(|file| file.ends_with(".tftest.hcl") || file.ends_with(".tftest.json"))
    }

    /// The files of values beside it.
    pub fn values(&self) -> impl Iterator<Item = &str> {
        let files = self.files.iter().map(String::as_str);
        files.filter(|file| file.ends_with(".tfvars") || file.ends_with(".tfvars.json"))
    }
}

/// Whether every run takes this file of values without being told to.
pub fn is_taken_by_itself(values: &str) -> bool {
    let name = values.strip_suffix(".json").unwrap_or(values);
    name == "terraform.tfvars" || name.ends_with(".auto.tfvars")
}

/// Whether the checkout is one that Terragrunt works in, by what [`guess`] found there: then
/// its folder `live` has that name from Terragrunt.
pub fn is_terragrunts(folders: &[Folder]) -> bool {
    let has = |folder: &Folder, name: &str| folder.files.iter().any(|file| file == name);
    folders
        .iter()
        .any(|one| has(one, "root.hcl") || one.path.is_empty() && has(one, "terragrunt.hcl"))
}

/// What was read of a checkout's folders, by folder.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Read {
    pub configs: BTreeMap<String, Config>,
    /// The folders `init` put modules in, from the folder it was run in.
    pub installed: BTreeMap<String, Vec<String>>,
    /// Folders whose `terragrunt.hcl` says where its code comes from.
    pub units: BTreeSet<String>,
}

/// Whether a `terragrunt.hcl` has code of its own to run: `terraform` with a
/// `source`, whatever that is.
pub fn is_unit(text: &str) -> bool {
    let body = Body::read(text);
    body.blocks("terraform").any(|block| block.body.attribute("source").is_some())
}

/// The folders of `listing` that are something of Terraform's, by path.
pub fn guess(listing: &Listing, read: &Read) -> Vec<Folder> {
    let calls = calls(read);
    let called: BTreeSet<&str> = calls.values().flatten().map(String::as_str).collect();
    let kind = |path: &str, files: &[String]| {
        let has = |name: &str| files.iter().any(|file| file == name);
        let is_under = |names: &[&str]| path.split('/').any(|part| names.contains(&part));
        if has("root.hcl") || has("terragrunt.hcl") {
            let is_unit = read.units.contains(path) && !has("root.hcl") && !path.is_empty();
            return Some(if is_unit { Kind::Unit } else { Kind::Settings });
        }
        if !files.iter().any(|file| is_config(file)) {
            return None;
        }
        // Only a root has a backend. Otherwise what nobody calls is one.
        let has_backend = read.configs.get(path).is_some_and(|config| config.backend.is_some());
        Some(if has_backend {
            Kind::Root
        } else if called.contains(path) || is_under(&["modules"]) {
            Kind::Module
        } else if is_under(&["example", "examples", "test", "tests"]) {
            Kind::Example
        } else {
            Kind::Root
        })
    };
    let folders = listing.folders.iter().filter_map(|(path, files)| {
        let kind = kind(path, files)?;
        Some(Folder { path: path.clone(), kind, files: files.clone() })
    });
    folders.collect()
}

/// A module's folder in the checkout, called from `folder` with a `source` that
/// is a path. `None` for one from elsewhere, or above the top.
pub fn local(source: &str, folder: &str) -> Option<String> {
    if !source.starts_with("./") && !source.starts_with("../") {
        return None;
    }
    let mut parts: Vec<&str> = folder.split('/').filter(|part| !part.is_empty()).collect();
    for part in source.split('/') {
        match part {
            "" | "." => {}
            ".." => _ = parts.pop()?,
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

/// The folders each folder calls.
pub fn calls(read: &Read) -> BTreeMap<&str, BTreeSet<String>> {
    let mut calls: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    for (folder, config) in &read.configs {
        let sources = config.modules.iter().filter_map(|module| local(&module.source, folder));
        calls.entry(folder).or_default().extend(sources);
    }
    for (folder, installed) in &read.installed {
        // `modules/net` there is what `./modules/net` is in a source.
        let folders = installed.iter().filter_map(|to| local(&format!("./{to}"), folder));
        calls.entry(folder).or_default().extend(folders.filter(|to| !is_passed(to)));
    }
    calls
}

/// Which of `roots` call each folder, through others too.
pub fn callers<'r>(
    roots: impl IntoIterator<Item = &'r str>,
    calls: &BTreeMap<&str, BTreeSet<String>>,
) -> BTreeMap<String, BTreeSet<&'r str>> {
    let mut callers: BTreeMap<String, BTreeSet<&str>> = BTreeMap::new();
    for root in roots {
        let mut seen = BTreeSet::new();
        let mut next = vec![root];
        while let Some(folder) = next.pop() {
            for called in calls.get(folder).into_iter().flatten() {
                if seen.insert(called) {
                    next.push(called);
                }
            }
        }
        for called in seen {
            callers.entry(called.clone()).or_default().insert(root);
        }
    }
    callers
}

/// The nearest of `roots` at `folder` or above it: a template or a policy under a
/// root is the root's.
pub fn nearest<'r>(folder: &str, roots: &BTreeSet<&'r str>) -> Option<&'r str> {
    let mut folder = folder;
    loop {
        if let Some(root) = roots.get(folder) {
            return Some(root);
        }
        if folder.is_empty() {
            return None;
        }
        folder = folder.rsplit_once('/').map_or("", |(above, _)| above);
    }
}

/// The roots that would do something else for `changed`, paths from the top: those
/// a file is in, and those that call a module it is in.
pub fn touched<'r>(
    changed: impl IntoIterator<Item = &'r str>,
    roots: &BTreeSet<&'r str>,
    callers: &BTreeMap<String, BTreeSet<&'r str>>,
) -> BTreeSet<&'r str> {
    let modules: BTreeSet<&str> = callers.keys().map(String::as_str).collect();
    let mut touched = BTreeSet::new();
    for path in changed {
        let folder = path.rsplit_once('/').map_or("", |(folder, _)| folder);
        touched.extend(nearest(folder, roots));
        // Every module it is under: one may lie in another's folder.
        let mut above = Some(folder);
        while let Some(module) = above.and_then(|folder| nearest(folder, &modules)) {
            touched.extend(&callers[module]);
            above = module.rsplit_once('/').map(|(above, _)| above);
        }
    }
    touched
}
