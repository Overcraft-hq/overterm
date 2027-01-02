//! The files of a checkout: the one module that opens any. It reads, blocking,
//! and only inside the checkout: a link in somebody's repository may lead to a
//! file of the person's, and the name of a workspace is shown. A state is never
//! opened, only looked for.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::ffi::OsString;
use std::fmt;
use std::fs;
use std::io::{ErrorKind, Read as _};
use std::path::Component::Normal;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use sha2::{Digest as _, Sha256};

use crate::backend::{self, Backend, DEFAULT, without_dots};
use crate::card::Twin;
use crate::cause::Sources;
use crate::config::{
    Config, Installed, Locked, installed, is_as_written, is_config, is_tofu, locked,
};
use crate::fetch::{Fetches, is_path};
use crate::risks::{self, Risk};
use crate::roots::{self, Listing, is_passed, is_taken_by_itself, is_terraforms};
use crate::testing::{self, Code, Module, Reach, TestFile, Tests};
use crate::version::{FILES, OpenTofu, Pin, Tool, Wanted, pinned};

const KB: u64 = 1024;
/// One file of configuration.
const CONFIG: u64 = 256 * KB;
/// One of the tests, and how many there are.
const TEST: u64 = 256 * KB;
const MOST_TESTS: usize = 200;
/// How many folders of modules are read for them.
const MOST_MODULES: usize = 400;
/// How many of them a folder has, and what those of a checkout come to.
const MOST_CONFIGS: usize = 120;
const ALL_CONFIGS: u64 = 64 * KB * KB;
/// What is summed of a plan's files, before only their dates count.
const ALL_CONTENTS: u64 = 64 * KB * KB;
/// The lock file, and what `init` wrote down.
const RECORD: u64 = KB * KB;
const MODULES: u64 = 4 * KB * KB;
const PINS: u64 = 64 * KB;

/// How far the walk goes where git can't say what there is.
const DEEPEST: usize = 8;
const MOST_ENTRIES: usize = 20_000;

/// Folders of what was built or fetched.
const PASSED: [&str; 10] = [
    "DerivedData",
    "Library",
    "Pods",
    "__pycache__",
    "build",
    "dist",
    "node_modules",
    "target",
    "vendor",
    "venv",
];

/// Why a path that somebody named isn't followed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotOurs {
    /// A path from the top is a name after a name: no `..`, no `~`, no disk.
    NoPath,
    Missing,
    /// By a link.
    Outside,
    NoFile,
    NoFolder,
}

impl fmt::Display for NotOurs {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        out.write_str(match self {
            Self::NoPath => "it has to be a path inside your checkout, from its top, without “..”",
            Self::Missing => "there is no such thing in the checkout",
            Self::Outside => "it leads out of your checkout",
            Self::NoFile => "it is no file",
            Self::NoFolder => "it is no folder",
        })
    }
}

impl std::error::Error for NotOurs {}

/// `path` where it can only lead down, as it is written. `.` and nothing are the top.
fn within(path: &str) -> Result<&Path, NotOurs> {
    let is_down = |part| matches!(part, Normal(_) | std::path::Component::CurDir);
    // Windows takes the one for the other, and elsewhere no such name is Terraform's.
    let is_odd = path.len() > 1024 || path.starts_with('~') || path.contains(['\0', '\\', ':']);
    let path = Path::new(path);
    if is_odd || !path.components().all(is_down) { Err(NotOurs::NoPath) } else { Ok(path) }
}

/// The top folder of a checkout.
#[derive(Clone, Debug)]
pub struct Checkout {
    /// As the disk has it, without links.
    top: PathBuf,
}

/// What a root says of itself, and what `init` left in it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Root {
    pub config: Config,
    pub workspace: Workspace,
    /// What `init` wrote down of the backend: the one terraform reads.
    pub written_down: Option<Backend>,
    pub installed: Vec<Installed>,
    /// `None` without a lock file.
    pub locked: Option<Vec<Locked>>,
    /// Required providers that the lock file, where there is one, hasn't got.
    pub unlocked: Vec<String>,
    /// It requires providers, and has neither a lock file nor any of them.
    pub lacks_init: bool,
    /// The folders of a local backend's other workspaces.
    pub local_workspaces: Vec<String>,
    /// Whether a local backend's state is there. `None` for another backend's,
    /// and for a file outside the checkout, which isn't looked for.
    pub has_local_state: Option<bool>,
    /// The files of values that every run takes without being told to, by name.
    pub var_files: Vec<String>,
    pub wanted: Wanted,
    pub tofu: Option<OpenTofu>,
    /// Files of `init`'s that are there and weren't read.
    pub unread: Vec<&'static str>,
}

/// The workspace that is selected in a root.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Workspace {
    /// Nobody chose one.
    #[default]
    Default,
    Named(String),
    /// Something is chosen that Terraform would give no workspace for a name, or
    /// can't be read.
    Odd,
}

impl Workspace {
    fn read(text: &[u8]) -> Self {
        let name = str::from_utf8(text).map(str::trim);
        match name {
            Ok("") => Self::Default,
            Ok(name) if is_workspace(name) => Self::Named(name.to_owned()),
            _ => Self::Odd,
        }
    }

    pub fn name(&self) -> Option<&str> {
        match self {
            Self::Default => Some(DEFAULT),
            Self::Named(name) => Some(name),
            Self::Odd => None,
        }
    }

    pub fn is_named(&self) -> bool {
        matches!(self, Self::Named(_))
    }
}

/// Whether a workspace may be called so: what an address takes as it is, and no
/// way out of the folder that has its name, nor a flag.
pub fn is_workspace(name: &str) -> bool {
    let is_letter = |byte: u8| byte.is_ascii_alphanumeric() || b"-_.~$&+=:@".contains(&byte);
    let is_way = matches!(name, "." | "..") || name.starts_with('-');
    !name.is_empty() && name.len() <= 90 && !is_way && name.bytes().all(is_letter)
}

impl Root {
    /// The backend whose state terraform reads here, a local one where none is
    /// named. `None` where a file that wasn't read may name another.
    pub fn backend(&self) -> Option<Backend> {
        if self.unread.contains(&WRITTEN_DOWN) {
            return None;
        }
        let named = self.written_down.as_ref().or(self.config.backend.as_ref());
        match named {
            Some(backend) => Some(backend.clone()),
            None => self.config.unread.is_empty().then(|| Backend::new("local")),
        }
    }

    /// Every backend that a run here may use: that one, and the one that the files name by
    /// now, which the next `init` takes.
    pub fn backends(&self) -> Vec<Backend> {
        let is_whole = self.config.unread.is_empty();
        let named = self.config.backend.clone();
        let named = named.or_else(|| is_whole.then(|| Backend::new("local")));
        let mut all: Vec<_> = self.written_down.iter().cloned().chain(named).collect();
        all.dedup();
        all
    }

    /// Whether the configuration names another backend than `init` wrote down.
    pub fn has_changed_since_init(&self) -> bool {
        let both = self.config.backend.as_ref().zip(self.written_down.as_ref());
        both.is_some_and(|(config, init)| config.has_changed_since(init))
    }
}

const ENVIRONMENT: &str = ".terraform/environment";
pub(crate) const WRITTEN_DOWN: &str = ".terraform/terraform.tfstate";
const MANIFEST: &str = ".terraform/modules/modules.json";
pub(crate) const LOCK: &str = ".terraform.lock.hcl";

/// A file that is there and isn't read: too large, no file, or a link out of the
/// checkout.
struct Unread;

/// What a folder has. `None` where not all of it can be said.
fn names(folder: &Path) -> Option<Vec<OsString>> {
    let entries = fs::read_dir(folder).ok()?;
    entries.map(|entry| entry.ok().map(|entry| entry.file_name())).collect()
}

/// The files in `folder`, by name.
fn listed(folder: &Path) -> Option<Vec<String>> {
    let entries = fs::read_dir(folder).ok()?.flatten();
    let mut names: Vec<_> =
        entries.filter_map(|entry| entry.file_name().into_string().ok()).collect();
    names.sort();
    Some(names)
}

/// Those with its configuration.
fn configs(folder: &Path) -> Option<Vec<String>> {
    let mut names = listed(folder)?;
    names.retain(|name| is_config(name));
    Some(names)
}

/// The checkout that `folder` is in, or the folder alone where it is in none; and where the
/// folder really is.
pub fn checkout_at(folder: &Path, home: &Path) -> Option<(Checkout, PathBuf)> {
    let folder = folder.canonicalize().ok()?;
    let top = folder.ancestors().find(|one| one.join(".git").exists());
    // A home may be a repository too, and none that is opened.
    let checkout = top.and_then(|top| Checkout::open(top, home));
    let checkout = checkout.or_else(|| Checkout::open(&folder, home))?;
    Some((checkout, folder))
}

/// What the root in `folder` says, wherever that is.
pub fn root_at(folder: &Path, home: &Path) -> Option<Root> {
    let (checkout, folder) = checkout_at(folder, home)?;
    let path = folder.strip_prefix(checkout.top()).ok()?.to_str()?;
    checkout.root(path)
}

/// The files that a plan of a folder reads, by what is in them and not by when they were
/// written: one that is moved in keeps its old date. It holds none of it, only sums.
#[derive(Clone, PartialEq, Eq)]
pub struct Contents(BTreeMap<PathBuf, Held>);

#[derive(Clone, PartialEq, Eq)]
enum Held {
    Sum([u8; 32]),
    /// How large it is and when it was written, of what isn't opened.
    Written(Option<(u64, SystemTime)>),
}

/// Those of the root in `folder`, wherever that is. `None` where it can't be looked at.
pub fn contents_at(folder: &Path, home: &Path) -> Option<Contents> {
    let (checkout, folder) = checkout_at(folder, home)?;
    checkout.contents(&folder)
}

impl fmt::Debug for Contents {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        write!(out, "Contents({} files)", self.0.len())
    }
}

impl Checkout {
    /// `None` for the person's own folder and all that is above it, whatever they
    /// hold: a guess would go through everything they have.
    pub fn open(top: &Path, home: &Path) -> Option<Self> {
        let top = top.canonicalize().ok()?;
        let homes = [home.canonicalize().ok(), Some(without_dots(home))];
        let is_above = homes.iter().flatten().any(|home| home.starts_with(&top));
        (!is_above && top.is_dir()).then_some(Self { top })
    }

    pub fn top(&self) -> &Path {
        &self.top
    }

    /// A folder of the checkout, by its path from the top.
    fn folder(&self, path: &str) -> Option<PathBuf> {
        let folder = self.top.join(path).canonicalize().ok()?;
        (folder.starts_with(&self.top) && folder.is_dir()).then_some(folder)
    }

    /// `Ok(None)` where there is no such file.
    fn file(&self, path: &Path, most: u64) -> Result<Option<Vec<u8>>, Unread> {
        match path.symlink_metadata() {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(Unread),
            Ok(_) => {}
        }
        let path = path.canonicalize().map_err(|_| Unread)?;
        // Not by opening it: a pipe would wait for somebody to write.
        let is_file = path.metadata().is_ok_and(|about| about.is_file() && about.len() <= most);
        if !is_file || !path.starts_with(&self.top) {
            return Err(Unread);
        }
        let mut bytes = Vec::new();
        let file = fs::File::open(&path).map_err(|_| Unread)?;
        file.take(most + 1).read_to_end(&mut bytes).map_err(|_| Unread)?;
        if bytes.len() as u64 > most { Err(Unread) } else { Ok(Some(bytes)) }
    }

    /// What the files `names` of `folder` say, and which of them weren't read.
    fn config(&self, folder: &Path, names: &[String], left: &mut u64) -> Config {
        let mut files = Vec::new();
        let mut unread = Vec::new();
        for (at, name) in names.iter().filter(|name| is_config(name)).enumerate() {
            let most = if at < MOST_CONFIGS { CONFIG.min(*left) } else { 0 };
            match self.file(&folder.join(name), most) {
                Ok(Some(bytes)) => {
                    *left -= bytes.len() as u64;
                    files.push((name.as_str(), bytes));
                }
                Ok(None) => {}
                Err(Unread) => unread.push(name.clone()),
            }
        }
        let mut config = Config::read(files.iter().map(|(name, bytes)| (*name, bytes.as_slice())));
        config.unread.extend(unread);
        config
    }

    /// What the folders of `listing` say, as far as the guess needs it.
    pub fn read(&self, listing: &Listing) -> roots::Read {
        let mut read = roots::Read::default();
        let mut left = ALL_CONFIGS;
        for (path, files) in &listing.folders {
            let Some(folder) = self.folder(path) else { continue };
            if files.iter().any(|file| is_config(file)) {
                read.configs.insert(path.clone(), self.config(&folder, files, &mut left));
                let modules = self.file(&folder.join(MANIFEST), MODULES).ok().flatten();
                let modules = modules.and_then(|json| installed(&json).ok()).unwrap_or_default();
                if !modules.is_empty() {
                    let folders = modules.into_iter().map(|module| module.folder);
                    read.installed.insert(path.clone(), folders.collect());
                }
            }
            if files.iter().any(|file| file == "terragrunt.hcl") {
                let text = self.file(&folder.join("terragrunt.hcl"), CONFIG).ok().flatten();
                if text.is_some_and(|text| roots::is_unit(&String::from_utf8_lossy(&text))) {
                    read.units.insert(path.clone());
                }
            }
        }
        read
    }

    /// The tests that terraform would run in `folder`, or the one that is called `only`,
    /// each with what it reaches. `None` where that isn't a folder of the checkout.
    pub fn tests(&self, folder: &Path, only: Option<&str>) -> Option<Tests> {
        let folder = folder.canonicalize().ok().filter(|folder| folder.starts_with(&self.top))?;
        let paths = match self.test_paths(&folder) {
            Ok(paths) => paths,
            Err(path) => {
                let reaches = [Reach::Unread(path.clone())].into();
                return Some(Tests { files: vec![TestFile { path, reaches }] });
            }
        };

        let mut left = ALL_CONFIGS;
        let mut root = self.code(&folder, "", &mut left);
        let modules = self.modules(&folder, &mut left).unwrap_or_else(|Unread| {
            root.unread.push(MANIFEST.to_owned());
            Vec::new()
        });
        let is_asked = |path: &&String| only.is_none_or(|only| only == **path);
        let file = |(at, path): (usize, &String)| {
            let text = self.test_text(&folder, at, path);
            let reaches = testing::reaches(path, text.as_deref(), &paths, &root, &modules);
            TestFile { path: path.clone(), reaches }
        };
        Some(Tests { files: paths.iter().filter(is_asked).enumerate().map(file).collect() })
    }

    /// Those of `folder`, by their paths from there. An error is the path of the folder that
    /// can't be listed.
    fn test_paths(&self, folder: &Path) -> Result<Vec<String>, String> {
        let mut paths = Vec::new();
        for (inside, before) in [("", ""), ("tests", "tests/")] {
            let place = folder.join(inside);
            if place.symlink_metadata().is_err() {
                continue;
            }
            let there = place.canonicalize().ok().filter(|place| place.starts_with(&self.top));
            let Some(names) = there.and_then(|place| names(&place)) else {
                return Err(if inside.is_empty() { "." } else { inside }.to_owned());
            };
            for name in names {
                let name = name.to_string_lossy();
                // Only the folder's own hidden files are passed over.
                if testing::is_test(&name) && (!before.is_empty() || !name.starts_with('.')) {
                    paths.push(format!("{before}{name}"));
                }
            }
        }
        paths.sort();
        Ok(paths)
    }

    /// Of the test at `at` in their list. Of two fields with one name JSON's readers take the
    /// last, and terraform both.
    fn test_text(&self, folder: &Path, at: usize, path: &str) -> Option<String> {
        let is_read = at < MOST_TESTS && path.ends_with(".hcl");
        let bytes = is_read.then(|| self.file(&folder.join(path), TEST).ok().flatten());
        bytes.flatten().and_then(|bytes| String::from_utf8(bytes).ok())
    }

    /// What an init of `folder` gets from elsewhere, for its code and that of every module
    /// it calls in this checkout, and for its tests. `None` where it isn't a folder of the
    /// checkout.
    pub fn fetches(&self, folder: &Path) -> Option<Fetches> {
        let folder = folder.canonicalize().ok().filter(|folder| folder.starts_with(&self.top))?;
        let mut fetches = Fetches::default();
        let lock = self.file(&folder.join(LOCK), RECORD).unwrap_or_else(|Unread| {
            fetches.unread.insert(LOCK.to_owned());
            None
        });
        fetches.has_lock = lock.is_some();
        let locked = locked(&String::from_utf8_lossy(&lock.unwrap_or_default()));

        let mut called = Vec::new();
        match self.test_paths(&folder) {
            Err(path) => _ = fetches.unread.insert(path),
            Ok(paths) => {
                for (at, path) in paths.iter().enumerate() {
                    let text = self.test_text(&folder, at, path);
                    let modules = text.as_deref().and_then(testing::modules);
                    match modules {
                        Some(modules) => called.extend(modules),
                        None => _ = fetches.unread.insert(path.clone()),
                    }
                }
            }
        }
        called.iter().for_each(|module| fetches.add_module(module));

        let mut left = ALL_CONFIGS;
        let mut seen = BTreeSet::new();
        // Each with what its files are said with.
        let mut next = vec![(folder.clone(), String::new())];
        while let Some((place, before)) = next.pop() {
            if !seen.insert(place.clone()) {
                continue;
            }
            if seen.len() > MOST_MODULES {
                fetches.unread.insert(before);
                break;
            }
            let code = self.code(&place, &before, &mut left);
            fetches.add(&code, &locked);
            let mut calls: Vec<_> =
                code.files.iter().flat_map(|file| &file.modules).cloned().collect();
            if place == folder {
                calls.append(&mut called);
            }
            for module in calls.iter().filter(|module| is_path(&module.source)) {
                let there = place.join(&module.source).canonicalize().ok();
                let there = there.filter(|it| it.starts_with(&self.top) && it.is_dir());
                let Some(there) = there else {
                    fetches.unread.insert(format!("{before}{}", module.source));
                    continue;
                };
                let path = there.strip_prefix(&self.top).unwrap_or(&there);
                let parts = path.components().map(|it| it.as_os_str().to_string_lossy());
                let path = parts.collect::<Vec<_>>().join("/");
                next.push((there, format!("{path}/")));
            }
        }
        Some(fetches)
    }

    /// What a plan of the code in `folder` runs or reaches, that of every module that
    /// `init` put there too. `None` where it isn't a folder of the checkout.
    pub fn risks(&self, folder: &Path) -> Option<BTreeSet<Risk>> {
        let folder = folder.canonicalize().ok().filter(|folder| folder.starts_with(&self.top))?;
        let mut left = ALL_CONFIGS;
        let mut root = self.code(&folder, "", &mut left);
        let modules = self.modules(&folder, &mut left).unwrap_or_else(|Unread| {
            root.unread.push(MANIFEST.to_owned());
            Vec::new()
        });
        let lock = self.file(&folder.join(LOCK), RECORD).unwrap_or_else(|Unread| {
            root.unread.push(LOCK.to_owned());
            None
        });
        let locked = locked(&String::from_utf8_lossy(&lock.unwrap_or_default()));
        let code = std::iter::once(&root).chain(modules.iter().map(|module| &module.code));
        Some(risks::risks(code, &locked))
    }

    /// The same with where each is: `""` for the root's own code and its providers, else the
    /// module's folder from the top. The modules that the code calls in this checkout are
    /// read too, whether an init has seen them or not.
    pub fn risks_by_place(&self, folder: &Path) -> Option<BTreeMap<String, BTreeSet<Risk>>> {
        let folder = folder.canonicalize().ok().filter(|folder| folder.starts_with(&self.top))?;
        let mut found: BTreeMap<String, BTreeSet<Risk>> = BTreeMap::new();
        let mut own = |risk: Risk| _ = found.entry(String::new()).or_default().insert(risk);
        let mut next = vec![folder.clone()];
        let manifest = self.file(&folder.join(MANIFEST), MODULES);
        let listed = manifest.and_then(|json| match json {
            None => Ok(Vec::new()),
            Some(json) if is_as_written(&json) => installed(&json).map_err(|_| Unread),
            Some(_) => Err(Unread),
        });
        match listed {
            Err(Unread) => own(Risk::Unread(MANIFEST.to_owned())),
            Ok(listed) => {
                for module in listed {
                    match self.below(&folder, &module.folder) {
                        Some(there) => next.push(there),
                        None => own(Risk::Unread(module.folder)),
                    }
                }
            }
        }
        match self.file(&folder.join(LOCK), RECORD) {
            Err(Unread) => own(Risk::Unread(LOCK.to_owned())),
            Ok(lock) => {
                let locked = locked(&String::from_utf8_lossy(&lock.unwrap_or_default()));
                risks::risks([], &locked).into_iter().for_each(own);
            }
        }

        let mut left = ALL_CONFIGS;
        let mut seen = BTreeSet::new();
        while let Some(place) = next.pop() {
            if !seen.insert(place.clone()) {
                continue;
            }
            let path = if place == folder { String::new() } else { self.path_of(&place) };
            if seen.len() > MOST_MODULES {
                found.entry(String::new()).or_default().insert(Risk::Unread(path));
                break;
            }
            if names(&place).is_none() {
                found.entry(path).or_default().insert(Risk::Unread(".".to_owned()));
                continue;
            }
            let code = self.code(&place, "", &mut left);
            let mut risks = risks::risks([&code], &[]);
            let calls = code.files.iter().flat_map(|file| &file.modules);
            for module in calls.filter(|module| is_path(&module.source)) {
                match self.below(&place, &module.source) {
                    Some(there) => next.push(there),
                    None => _ = risks.insert(Risk::Unread(module.source.clone())),
                }
            }
            if !risks.is_empty() {
                found.entry(path).or_default().extend(risks);
            }
        }
        Some(found)
    }

    /// The folder that `path` leads to from `place`, inside the checkout.
    fn below(&self, place: &Path, path: &str) -> Option<PathBuf> {
        let there = place.join(path).canonicalize().ok()?;
        (there.starts_with(&self.top) && there.is_dir()).then_some(there)
    }

    /// From the top, `/` between its parts.
    fn path_of(&self, place: &Path) -> String {
        let path = place.strip_prefix(&self.top).unwrap_or(place);
        let parts = path.components().map(|it| it.as_os_str().to_string_lossy());
        parts.collect::<Vec<_>>().join("/")
    }

    /// Opens a file at `path`, from the top, for whoever may have named another by it: an
    /// agent. What is read then is the file that was looked at, whatever becomes of the
    /// path meanwhile.
    pub fn open_file(&self, path: &str) -> Result<fs::File, NotOurs> {
        let path = self.top.join(within(path)?);
        // Not by opening it: a pipe would wait for somebody to write.
        let about = path.symlink_metadata().map_err(|_| NotOurs::Missing)?;
        if !about.is_file() && !about.is_symlink() {
            return Err(NotOurs::NoFile);
        }
        let real = |path: &Path| {
            let real = path.canonicalize().map_err(|_| NotOurs::Missing)?;
            if real.starts_with(&self.top) { Ok(real) } else { Err(NotOurs::Outside) }
        };
        let file = fs::File::open(real(&path)?).map_err(|_| NotOurs::Missing)?;
        // A folder on the way may have become a link since.
        let is_same = same_file::Handle::from_file(file.try_clone().map_err(|_| NotOurs::Missing)?)
            .is_ok_and(|opened| {
                real(&path).is_ok_and(|now| {
                    same_file::Handle::from_path(now).is_ok_and(|now| now == opened)
                })
            });
        match file.metadata() {
            _ if !is_same => Err(NotOurs::Outside),
            Ok(about) if about.is_file() => Ok(file),
            _ => Err(NotOurs::NoFile),
        }
    }

    /// A folder at `path`, from the top, which somebody else has named: by where it really
    /// is, from the top too.
    pub fn named_folder(&self, path: &str) -> Result<String, NotOurs> {
        let real = self.top.join(within(path)?).canonicalize().map_err(|_| NotOurs::Missing)?;
        let inside = real.strip_prefix(&self.top).map_err(|_| NotOurs::Outside)?;
        if !real.is_dir() {
            return Err(NotOurs::NoFolder);
        }
        let parts = inside.components().map(|part| part.as_os_str().to_str());
        Ok(parts.collect::<Option<Vec<_>>>().ok_or(NotOurs::Missing)?.join("/"))
    }

    /// What a plan of `folder` reads, as it is now: code, values and the lock file, those of
    /// its modules too. *Not in it* is what the code itself reads by a path (`file()`, a
    /// template).
    fn contents(&self, folder: &Path) -> Option<Contents> {
        let modules = self.file(&folder.join(MANIFEST), MODULES).ok().flatten();
        let modules = modules.and_then(|json| installed(&json).ok()).unwrap_or_default();
        let folders = modules.into_iter().take(MOST_MODULES).map(|one| folder.join(one.folder));
        let folders: BTreeSet<PathBuf> = folders.chain([folder.to_owned()]).collect();
        let files = folders.iter().filter_map(|folder| fs::read_dir(folder).ok()).flatten();
        let ours =
            files.flatten().filter(|file| is_terraforms(&file.file_name().to_string_lossy()));
        let mut left = ALL_CONTENTS;
        Some(Contents(ours.map(|file| (file.path(), self.held(&file.path(), &mut left))).collect()))
    }

    fn held(&self, path: &Path, left: &mut u64) -> Held {
        if let Ok(Some(bytes)) = self.file(path, *left) {
            *left -= bytes.len() as u64;
            return Held::Sum(Sha256::digest(&bytes).into());
        }
        // Outside the checkout, where nothing is opened, or too large.
        let about = path.metadata().ok();
        Held::Written(about.and_then(|about| Some((about.len(), about.modified().ok()?))))
    }

    /// The code of every module that `init` put somewhere for `root`: terraform loads them
    /// from there, whatever the code says.
    fn modules(&self, root: &Path, left: &mut u64) -> Result<Vec<Module>, Unread> {
        let Some(json) = self.file(&root.join(MANIFEST), MODULES)? else { return Ok(Vec::new()) };
        let installed = installed(&json).ok().filter(|_| is_as_written(&json)).ok_or(Unread)?;
        let mut folders: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for module in installed {
            folders.entry(module.folder).or_default().push(module.key);
        }
        if folders.len() > MOST_MODULES {
            return Err(Unread);
        }
        let read = |(folder, keys): (String, _)| {
            let place = root.join(&folder).canonicalize().ok();
            let code = match place.filter(|place| place.starts_with(&self.top)) {
                Some(place) => self.code(&place, &format!("{folder}/"), left),
                None => Code { unread: vec![folder], ..Code::default() },
            };
            Module { keys, code }
        };
        Ok(folders.into_iter().map(read).collect())
    }

    /// The code in `folder`, whose files are said with `before` in front.
    fn code(&self, folder: &Path, before: &str, left: &mut u64) -> Code {
        let mut code = Code::default();
        let Some(names) = names(folder) else {
            code.unread.push(before.to_owned());
            return code;
        };
        let names = names.iter().map(|name| name.to_string_lossy());
        for (at, name) in names.filter(|name| is_config(name)).enumerate() {
            // Of two fields with one name JSON's readers take the last, and terraform both.
            let is_read = at < MOST_CONFIGS && !name.ends_with(".json");
            let bytes = is_read.then(|| self.file(&folder.join(&*name), CONFIG.min(*left)));
            let Some(Ok(Some(bytes))) = bytes else {
                code.unread.push(format!("{before}{name}"));
                continue;
            };
            *left -= bytes.len() as u64;
            let config = Config::read([(&*name, bytes.as_slice())]);
            if !(config.unread.is_empty() && config.half_read.is_empty()) {
                code.unread.push(format!("{before}{name}"));
            }
            code.files.push(config);
        }
        code
    }

    /// Where the values of the root at `path` are written, its modules' too, and its blocks.
    /// `chosen` are the files that a run takes beside those it takes by itself, from the
    /// root's folder. What isn't read is missing.
    pub fn sources(&self, path: &str, chosen: &[String]) -> Sources {
        let Some(folder) = self.folder(path) else { return Sources::default() };
        let mut left = ALL_CONFIGS;
        let config = self.texts(&folder, &mut left, is_config);
        let all = names(&folder).unwrap_or_default();
        let mut own: Vec<String> =
            all.into_iter().filter_map(|name| name.into_string().ok()).collect();
        own.retain(|name| is_taken_by_itself(name));
        // `terraform.tfvars` comes before all the others, whatever they are called.
        own.sort_by_key(|name| (!name.starts_with("terraform.tfvars"), name.clone()));
        let values =
            own.iter().chain(chosen).filter_map(|name| self.text(&folder.join(name), &mut left));
        let values: Vec<(String, String)> = values.collect();
        fn borrowed(all: &[(String, String)]) -> impl Iterator<Item = (&str, &str)> {
            all.iter().map(|(file, text)| (&**file, &**text))
        }
        let mut sources = Sources::read(borrowed(&config), borrowed(&values));
        let manifest = self.file(&folder.join(MANIFEST), MODULES).ok().flatten();
        let modules = manifest.and_then(|json| installed(&json).ok()).unwrap_or_default();
        for module in modules.iter().take(MOST_MODULES) {
            // By a link it may lead anywhere.
            let Ok(Some(place)) = self.inside(&folder.join(&module.folder)) else { continue };
            let config = self.texts(&place, &mut left, is_config);
            sources.add_module(&module.address(), borrowed(&config));
        }
        sources
    }

    /// The files of `folder` that have such a name, by their paths from the top.
    fn texts(
        &self,
        folder: &Path,
        left: &mut u64,
        is_one: fn(&str) -> bool,
    ) -> Vec<(String, String)> {
        let names = names(folder).unwrap_or_default().into_iter();
        let mut names: Vec<String> = names.filter_map(|name| name.into_string().ok()).collect();
        names.retain(|name| is_one(name));
        names.sort();
        let names = names.iter().take(MOST_CONFIGS);
        names.filter_map(|name| self.text(&folder.join(name), left)).collect()
    }

    /// The path from the top as git writes it, and the text.
    fn text(&self, path: &Path, left: &mut u64) -> Option<(String, String)> {
        let bytes = self.file(path, CONFIG.min(*left)).ok().flatten()?;
        *left -= bytes.len() as u64;
        let path = without_dots(path);
        let parts = path.strip_prefix(&self.top).ok()?.components();
        let parts: Option<Vec<&str>> = parts.map(|part| part.as_os_str().to_str()).collect();
        Some((parts?.join("/"), String::from_utf8(bytes).ok()?))
    }

    /// What this checkout, the worktree `name` of a repository, says of the root at `path`,
    /// for a card of the same root in another worktree that has `workspace` selected. Nothing
    /// is read that the card doesn't say. `None` where the folder isn't there.
    pub fn twin(&self, name: &str, path: &str, workspace: Option<&str>) -> Option<Twin> {
        let folder = self.folder(path)?;
        let mut root = Root::default();
        self.read_what_init_left(&folder, &mut root);
        // Terraform goes by what init wrote down, where it did.
        if root.written_down.is_none() && !root.unread.contains(&WRITTEN_DOWN) {
            root.config = self.config(&folder, &configs(&folder)?, &mut { ALL_CONFIGS });
        }
        let backend = root.backend();
        let state = |workspace: &str| {
            let backend = backend.as_ref().filter(|backend| backend.kind == "local")?;
            self.inside(&backend.local_state(workspace, &folder)).ok()?
        };
        let selected = backend.as_ref().zip(root.workspace.name());
        Some(Twin {
            worktree: name.to_owned(),
            state: selected.and_then(|(it, name)| it.identity(name, &folder)),
            has_state: workspace.and_then(state).is_some(),
            locked: root.locked,
        })
    }

    /// The workspace that is selected in `folder`, the backend that init wrote down there, and
    /// the lock file; and which of them can't be read.
    fn read_what_init_left(&self, folder: &Path, root: &mut Root) {
        let mut file = |name: &'static str, most| {
            self.file(&folder.join(name), most).unwrap_or_else(|Unread| {
                root.unread.push(name);
                None
            })
        };
        let environment = file(ENVIRONMENT, 4 * KB);
        let written_down = file(WRITTEN_DOWN, RECORD);
        let lock = file(LOCK, RECORD);
        if let Some(name) = environment {
            root.workspace = Workspace::read(&name);
        }
        if root.unread.contains(&ENVIRONMENT) {
            root.workspace = Workspace::Odd;
        }
        match written_down.map(|json| backend::written_down(&json)) {
            Some(Ok(backend)) => root.written_down = backend,
            Some(Err(_)) => root.unread.push(WRITTEN_DOWN),
            None => {}
        }
        root.locked = lock.map(|text| locked(&String::from_utf8_lossy(&text)));
    }

    /// All that is known of the root at `path`, from the top.
    pub fn root(&self, path: &str) -> Option<Root> {
        let folder = self.folder(path)?;
        let mut names = listed(&folder)?;
        let var_files = names.iter().filter(|name| is_taken_by_itself(name)).cloned().collect();
        names.retain(|name| is_config(name));
        let config = self.config(&folder, &names, &mut { ALL_CONFIGS });
        let mut root = Root { config, var_files, ..Root::default() };
        self.read_what_init_left(&folder, &mut root);
        let modules = self.file(&folder.join(MANIFEST), MODULES).map_err(|Unread| ());
        match modules.and_then(|json| json.map(|json| installed(&json).map_err(|_| ())).transpose())
        {
            Ok(modules) => root.installed = modules.unwrap_or_default(),
            Err(()) => root.unread.push(MANIFEST),
        }
        match &root.locked {
            Some(locked) => {
                let unlocked = root.config.unlocked(locked);
                root.unlocked = unlocked.into_iter().map(str::to_owned).collect();
            }
            None => {
                root.lacks_init = !root.config.required_providers.is_empty()
                    && !root.unread.contains(&LOCK)
                    && !folder.join(".terraform/providers").exists();
            }
        }
        self.look_for_states(&folder, &mut root);
        let tofu = self.pins(&folder, &mut root.wanted);
        root.wanted.required = root.config.required_version.clone();
        let is_locked =
            |one: &Locked| one.provider.host.as_deref() == Some("registry.opentofu.org");
        root.tofu = if let Some(pin) = tofu {
            Some(OpenTofu::Pinned(pin))
        } else if root.locked.iter().flatten().any(is_locked) {
            Some(OpenTofu::Locked)
        } else {
            names.iter().any(|name| is_tofu(name)).then_some(OpenTofu::Files)
        };
        Some(root)
    }

    /// A local backend's workspaces, and whether the selected one has a state.
    fn look_for_states(&self, folder: &Path, root: &mut Root) {
        let Some(backend) = root.backend().filter(|backend| backend.kind == "local") else {
            return;
        };
        let workspaces = backend.local_workspaces(folder);
        if let Ok(Some(workspaces)) = self.inside(&workspaces) {
            let entries = fs::read_dir(workspaces).into_iter().flatten().flatten();
            let folders = entries.filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()));
            let names = folders.filter_map(|folder| folder.file_name().into_string().ok());
            root.local_workspaces =
                names.filter(|name| is_workspace(name) && !name.starts_with('.')).collect();
            root.local_workspaces.sort();
        }
        let Some(workspace) = root.workspace.name() else { return };
        let state = backend.local_state(workspace, folder);
        root.has_local_state = self.inside(&state).ok().map(|state| state.is_some());
    }

    /// Whether the state of `root`, which is in `folder`, is a file of this checkout, or
    /// will be one. Whoever works here may write what says where it is (a setting, what
    /// `init` wrote down, a link), and an agent is shown no other file by it.
    pub fn keeps_state(&self, root: &Root, folder: &Path) -> bool {
        let backend = root.backend().filter(|it| it.kind == "local" && it.unsaid.is_empty());
        let (Some(backend), Some(workspace), Ok(folder)) =
            (backend, root.workspace.name(), folder.canonicalize())
        else {
            return false;
        };
        let is_path = |name| {
            // An address loses who signs in to it, and so would a path that looks like one.
            backend.setting(name).is_none_or(|path| !path.starts_with('~') && !path.contains("://"))
        };
        let places = [
            backend.local_file(DEFAULT, &folder),
            backend.local_workspaces(&folder),
            backend.local_file(workspace, &folder),
        ];
        is_path("path") && is_path("workspace_dir") && places.iter().all(|it| self.leads_inside(it))
    }

    /// Whether the system finds `path` in the checkout, or nothing at all there. It goes
    /// link by link: `there/..` is not always where `there` is.
    fn leads_inside(&self, path: &Path) -> bool {
        if !without_dots(path).starts_with(&self.top) {
            return false;
        }
        for one in path.ancestors() {
            match one.canonicalize() {
                Ok(real) => {
                    let rest = path.strip_prefix(one).unwrap_or(path);
                    let is_below = rest.components().all(|part| matches!(part, Normal(_)));
                    return is_below && real.starts_with(&self.top);
                }
                // A link that leads nowhere yet isn't nothing.
                Err(error) if error.kind() == ErrorKind::NotFound => {
                    if one.symlink_metadata().is_ok() {
                        return false;
                    }
                }
                Err(_) => return false,
            }
        }
        false
    }

    /// Where `path` is on the disk, `None` where there is nothing. Not asked of the
    /// disk where it is outside as it is written: it may name another computer.
    fn inside(&self, path: &Path) -> Result<Option<PathBuf>, Unread> {
        let path = without_dots(path);
        if !path.starts_with(&self.top) {
            return Err(Unread);
        }
        // Where it isn't there, the folder it would be in may be outside by a link.
        for one in path.ancestors() {
            match one.canonicalize() {
                Ok(real) if !real.starts_with(&self.top) => return Err(Unread),
                Ok(real) => return Ok((one == path).then_some(real)),
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                Err(_) => return Err(Unread),
            }
        }
        Err(Unread)
    }

    /// The version that the nearest folder pins, from the root's up to the top;
    /// `Some` where it is tofu's and nothing there is terraform's.
    fn pins(&self, folder: &Path, wanted: &mut Wanted) -> Option<Pin> {
        for folder in folder.ancestors().take_while(|folder| folder.starts_with(&self.top)) {
            let files =
                FILES.map(|name| (name, self.file(&folder.join(name), PINS).ok().flatten()));
            let find = |tool| {
                files.iter().find_map(|(file, bytes)| {
                    let text = String::from_utf8_lossy(bytes.as_ref()?);
                    Some(Pin { version: pinned(tool, file, &text)?, file })
                })
            };
            wanted.pin = find(Tool::Terraform);
            if wanted.pin.is_some() {
                return None;
            }
            if let Some(pin) = find(Tool::OpenTofu) {
                return Some(pin);
            }
        }
        None
    }

    /// Terraform's files, for a repository that git can't list: by their names,
    /// no hidden folder and no link followed. `None` where no repository begins.
    pub fn walk(&self) -> Option<Listing> {
        self.top.join(".git").exists().then(|| {
            let mut paths = Vec::new();
            let mut is_cut = false;
            let mut entries = 0;
            let mut folders = VecDeque::from([(self.top.clone(), String::new(), 0)]);
            while let Some((folder, path, depth)) = folders.pop_front() {
                let Ok(all) = fs::read_dir(&folder) else {
                    is_cut = true;
                    continue;
                };
                for entry in all.flatten() {
                    entries += 1;
                    if entries > MOST_ENTRIES {
                        return Listing::of(paths.iter().map(String::as_str), true);
                    }
                    let (Ok(name), Ok(kind)) = (entry.file_name().into_string(), entry.file_type())
                    else {
                        is_cut = true;
                        continue;
                    };
                    let path =
                        if path.is_empty() { name.clone() } else { format!("{path}/{name}") };
                    if kind.is_file() && is_terraforms(&name) {
                        paths.push(path);
                    } else if kind.is_dir()
                        && !name.starts_with('.')
                        && !PASSED.contains(&&*name)
                        && !is_passed(&name)
                    {
                        match depth < DEEPEST {
                            true => folders.push_back((entry.path(), path, depth + 1)),
                            false => is_cut = true,
                        }
                    }
                }
            }
            Listing::of(paths.iter().map(String::as_str), is_cut)
        })
    }
}

/// Whether it says that nothing is there by that path, or no folder.
pub(crate) fn is_nothing(error: &std::io::Error) -> bool {
    use ErrorKind::{InvalidFilename, InvalidInput, NotADirectory, NotFound};
    matches!(error.kind(), NotFound | NotADirectory | InvalidInput | InvalidFilename)
}
