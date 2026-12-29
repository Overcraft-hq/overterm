//! The tools' caches: where each tool keeps its own, what cleans it, and what
//! that costs.
//!
//! A tool that has a command for it is cleaned by that command, which is typed
//! into a new tab and waits for the person's Return. The others' folders go to
//! the trash. Nothing here runs a tool, and nothing is cleaned unasked.

use std::cmp::Ordering;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};

use jiff::{SignedDuration, Timestamp};

use crate::cleaner::is_approved;
use crate::reclaim::Item;
use crate::system::{Entry, Files, Kind, Os, Trouble};
use crate::text;
use crate::walk::{Going, Limits, Stopped, Total, total};

mod mise;
mod places;
mod tools;

pub use mise::Pins;
pub use places::Places;

/// What cleaning one does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Clean {
    /// The tool's own command, typed as it is shown here.
    Command {
        line: String,
        /// Lists what would go; typed first, where the tool has it.
        dry_run: Option<String>,
    },
    /// These go to the trash.
    Trash(Vec<PathBuf>),
    /// Docker's page has its own way, with the engine's guards.
    Docker,
    /// Nothing: why.
    Nothing(String),
    /// It isn't read until the person asks: listing it is macOS's question.
    Look(String),
}

impl Clean {
    /// `Move ~/.gradle/caches to the Trash`.
    pub fn said(&self, home: &Path, os: Os) -> String {
        match self {
            Self::Command { line, .. } => line.clone(),
            Self::Trash(paths) => match &paths[..] {
                [one] => format!("Move {} to the {}", text::path(one, home), os.trash()),
                _ => format!("Move {} items to the {}", paths.len(), os.trash()),
            },
            Self::Docker => "Clean Up on the Docker page".to_owned(),
            Self::Nothing(why) | Self::Look(why) => why.clone(),
        }
    }

    pub fn cleans(&self) -> bool {
        !matches!(self, Self::Nothing(_) | Self::Look(_))
    }
}

/// One cache, where it is on this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cache {
    pub id: String,
    pub name: String,
    /// What is measured. Docker's engine says its own.
    pub paths: Vec<PathBuf>,
    pub clean: Clean,
    /// What cleaning it costs: `crates download again on the next build`.
    pub note: String,
    /// It costs more than time.
    pub is_strong: bool,
    /// Cleaning takes all that is measured. Where the tool keeps a part of it,
    /// its size is said with "up to".
    pub takes_all: bool,
}

impl Cache {
    pub(crate) fn new(id: &str, name: &str, paths: Vec<PathBuf>, clean: Clean, note: &str) -> Self {
        Self {
            id: id.to_owned(),
            name: name.to_owned(),
            paths,
            clean,
            note: note.to_owned(),
            is_strong: false,
            takes_all: true,
        }
    }
}

/// How far a [`Row`] is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    Measuring,
    Measured,
    /// Its command was typed: what is left isn't known until it is measured
    /// again.
    RanInTab,
    /// Why it couldn't be read.
    Unreadable(String),
}

/// A cache as the list shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub cache: Cache,
    pub size: Option<u64>,
    /// What cleaning it gives back: without the files that have a name
    /// elsewhere too, as pnpm's have in the projects.
    pub frees: Option<u64>,
    /// The size is of a part.
    pub is_partial: bool,
    /// So many folders in it couldn't be read.
    pub unreadable: u64,
    pub state: State,
    /// Its dry run was typed: the command itself is next.
    pub is_dry_run_typed: bool,
}

impl Row {
    pub fn new(cache: Cache, state: State) -> Self {
        Self {
            cache,
            size: None,
            frees: None,
            is_partial: false,
            unreadable: 0,
            state,
            is_dry_run_typed: false,
        }
    }

    pub fn of_size(cache: Cache, size: u64) -> Self {
        Self { size: Some(size), ..Self::new(cache, State::Measured) }
    }

    /// All of it was read.
    pub fn is_whole(&self) -> bool {
        self.state == State::Measured && !self.is_partial && self.unreadable == 0
    }

    pub fn size_text(&self) -> String {
        match &self.state {
            State::Measuring => return "measuring…".to_owned(),
            State::Unreadable(why) => return why.clone(),
            State::Measured | State::RanInTab => {}
        }
        let Some(size) = self.size else { return "—".to_owned() };
        let is_least = self.is_partial || self.unreadable > 0;
        let mut words = text::at_least(size, is_least);
        if self.unreadable > 0 {
            let folders = text::count(self.unreadable, "folder", "folders");
            words.push_str(&format!(" ({folders} not readable)"));
        }
        if let Some(frees) = self.frees.filter(|frees| *frees < size) {
            words.push_str(&format!(", frees up to {}", text::size(frees)));
        }
        words
    }

    /// What cleaning it gives back at most; `None`: nothing, or not known.
    pub fn could_go(&self) -> Option<u64> {
        let size =
            self.size.filter(|_| self.cache.clean.cleans() && self.state == State::Measured)?;
        Some(self.frees.map_or(size, |frees| frees.min(size))).filter(|size| *size > 0)
    }

    pub fn could_go_text(&self) -> Option<String> {
        let up_to = if self.cache.takes_all { "" } else { "up to " };
        self.could_go().map(|size| format!("{up_to}{}", text::size(size)))
    }

    /// The command that is typed next, and whether it is the dry run.
    pub fn next_command(&self) -> Option<(&str, bool)> {
        let Clean::Command { line, dry_run } = &self.cache.clean else { return None };
        match dry_run {
            Some(dry_run) if !self.is_dry_run_typed => Some((dry_run, true)),
            _ => Some((line, false)),
        }
    }
}

/// What the list is made for.
#[derive(Debug, Clone)]
pub struct Wants {
    /// The person has Docker's page.
    pub docker: bool,
    /// The person's folder for downloads, once they asked to look into it.
    pub downloads: Option<PathBuf>,
    /// The versions that their checkouts need.
    pub pins: Pins,
    /// Where they were told to keep what.
    pub places: Places,
    pub now: Timestamp,
}

/// An installer in the downloads that is older than this is offered.
const INSTALLER_AGE: SignedDuration = SignedDuration::from_hours(30 * 24);
const DOWNLOADS: &str = "downloads-installers";
/// The folder that the systems keep caches in, others of the rows among them.
const SEVERAL: &str = "lib-caches";

/// The caches that are there. On a system where cleaning isn't agreed to yet
/// only Docker's, which have a way of their own.
pub fn catalog(files: &dyn Files, home: &Path, wants: &Wants) -> Vec<Cache> {
    let mut caches = if wants.docker { docker() } else { Vec::new() };
    if is_approved(Os::HERE) {
        caches.append(&mut on(Os::HERE, files, home, wants));
    }
    caches
}

fn docker() -> Vec<Cache> {
    let row = |id, name| Cache::new(id, name, Vec::new(), Clean::Docker, "");
    let mut volumes = row("docker-volumes", "Docker volumes");
    (volumes.note, volumes.is_strong) = ("a volume’s data is gone for good".to_owned(), true);
    vec![
        row("docker-build", "Docker build cache"),
        row("docker-images", "Docker images"),
        row("docker-containers", "Docker stopped containers"),
        volumes,
    ]
}

/// `home/a/b`, with this system's own separators.
fn under(home: &Path, path: &str) -> PathBuf {
    path.split('/').fold(home.to_owned(), |path, part| path.join(part))
}

/// What lies in a folder; nothing where it can't be read.
pub(crate) fn entries(files: &dyn Files, folder: &Path) -> Vec<Entry> {
    let mut all = Vec::new();
    let _ = files.reader().list(folder, true, &mut |some| {
        all.extend_from_slice(some);
        ControlFlow::Continue(())
    });
    all.sort_by(|one, other| one.name.cmp(&other.name));
    all
}

/// Every tool's of one system, whether it is switched on there or not.
fn on(os: Os, files: &dyn Files, home: &Path, wants: &Wants) -> Vec<Cache> {
    let is_there = |path: &Path| files.look_through(path).is_ok();
    let mut caches = Vec::new();
    let places = &wants.places;
    let store = places.path("pnpm", home, Some(tools::pnpm_store(os)));
    if let Some(store) = store.filter(|it| is_there(it)) {
        caches.append(&mut pnpm(files, &store));
    }
    for tool in tools::TOOLS {
        let Some(path) = tool.path(os).or(tool.is_only_named().then_some("")) else { continue };
        let path = (!path.is_empty()).then_some(path);
        let path = places.path(tool.id, home, path).filter(|it| is_there(it));
        let Some(path) = path else { continue };
        if os != Os::Mac && tool.id == tools::YARN && !has_yarn_1(files, &path) {
            continue;
        }
        let clean = match tool.how {
            tools::How::Types(line, dry_run) => {
                Clean::Command { line: line.to_owned(), dry_run: dry_run.map(str::to_owned) }
            }
            tools::How::Whole => Clean::Trash(vec![path.clone()]),
            tools::How::Browsers if !places.is_own(tool.id) => Clean::Trash(vec![path.clone()]),
            tools::How::Browsers => {
                let inside = entries(files, &path).into_iter().filter(is_browser);
                trash_or_nothing(inside.map(|entry| path.join(entry.name)).collect())
            }
            tools::How::Parts(parts) => {
                let parts = parts.iter().map(|part| path.join(part)).filter(|part| is_there(part));
                trash_or_nothing(parts.collect())
            }
            tools::How::Inside => {
                let inside = entries(files, &path).into_iter();
                let inside = inside.filter(|entry| entry.name != ".DS_Store");
                trash_or_nothing(inside.map(|entry| path.join(entry.name)).collect())
            }
            tools::How::Not(why) => Clean::Nothing(why.to_owned()),
        };
        caches.push(Cache {
            is_strong: tool.is_strong,
            takes_all: tool.takes_all,
            ..Cache::new(tool.id, tool.name, vec![path], clean, tool.note)
        });
    }
    let installs = places.path("mise", home, Some(tools::mise_installs(os)));
    if let Some(installs) = installs.filter(|it| is_there(it)) {
        caches.push(mise::old_versions(files, &installs, &wants.pins));
    }
    caches.push(downloads(os, files, wants));
    caches
}

/// Yarn 1 keeps its own in a folder for its layout: `v6`.
fn has_yarn_1(files: &dyn Files, folder: &Path) -> bool {
    entries(files, folder).iter().any(|entry| {
        let layout = entry.name.to_str().and_then(|it| it.strip_prefix('v'));
        layout.is_some_and(|it| !it.is_empty() && it.chars().all(|c| c.is_ascii_digit()))
    })
}

/// As Playwright and Puppeteer name what they download: `chromium_headless_shell-1187`,
/// `chrome`.
fn is_browser(entry: &Entry) -> bool {
    const PUPPETEERS: [&str; 5] =
        ["chrome", "chrome-headless-shell", "chromedriver", "chromium", "firefox"];
    const PLAYWRIGHTS: [&str; 5] = ["chromium", "firefox", "webkit", "ffmpeg", "winldd"];
    let Some(name) = entry.name.to_str().filter(|_| entry.look.kind == Kind::Folder) else {
        return false;
    };
    let is_playwrights = || {
        let Some((kind, build)) = name.rsplit_once('-') else { return false };
        let is_build = !build.is_empty() && build.chars().all(|c| c.is_ascii_digit());
        is_build && PLAYWRIGHTS.iter().any(|it| kind.split(['_', '-']).next() == Some(it))
    };
    PUPPETEERS.contains(&name) || is_playwrights()
}

fn trash_or_nothing(paths: Vec<PathBuf>) -> Clean {
    if paths.is_empty() {
        Clean::Nothing("nothing to clean".to_owned())
    } else {
        Clean::Trash(paths)
    }
}

/// pnpm keeps a store for each layout: `v3`, `v10`. Its own command cleans the
/// newest alone, so the older ones, which nothing cleans, go to the trash.
fn pnpm(files: &dyn Files, store: &Path) -> Vec<Cache> {
    let number = |entry: &Entry| {
        let digits = entry.name.to_str()?.strip_prefix('v')?;
        let number: u32 = digits.parse().ok()?;
        (entry.look.kind == Kind::Folder && number.to_string() == digits).then_some(number)
    };
    let stores = entries(files, store);
    let mut layouts: Vec<u32> = stores.iter().filter_map(number).collect();
    layouts.sort_unstable();
    let newest = layouts.pop();
    let (name, path) = match newest {
        Some(number) => (format!("pnpm store (v{number})"), store.join(format!("v{number}"))),
        None => ("pnpm store".to_owned(), store.to_owned()),
    };
    let prune = Clean::Command { line: "pnpm store prune".to_owned(), dry_run: None };
    let note = "only what no project references goes";
    let mut caches =
        vec![Cache { takes_all: false, ..Cache::new("pnpm", &name, vec![path], prune, note) }];
    if !layouts.is_empty() {
        let names: Vec<String> = layouts.iter().map(|number| format!("v{number}")).collect();
        let paths: Vec<PathBuf> = names.iter().map(|name| store.join(name)).collect();
        let name = format!("Old pnpm stores ({})", names.join(", "));
        let note = "the pnpm you have no longer uses these; projects installed with an older pnpm \
                    keep working — their node_modules hold the files — and install again from the \
                    current store";
        caches.push(Cache::new("pnpm-old", &name, paths.clone(), Clean::Trash(paths), note));
    }
    caches
}

fn downloads(os: Os, files: &dyn Files, wants: &Wants) -> Cache {
    const NAME: &str = "Old installers in Downloads";
    let Some(folder) = &wants.downloads else {
        let why = Clean::Look("not read until you press Look in Downloads".to_owned());
        let note = match os {
            Os::Mac => "macOS may ask first: Downloads is one of the folders it protects",
            Os::Linux | Os::Windows => "",
        };
        return Cache::new(DOWNLOADS, NAME, Vec::new(), why, note);
    };
    let kinds = tools::installers(os);
    let oldest = (wants.now - INSTALLER_AGE).as_second();
    let is_old = |entry: &Entry| {
        let path = Path::new(&entry.name);
        let kind = path.extension().and_then(|kind| kind.to_str()).unwrap_or_default();
        entry.look.kind == Kind::File
            && !entry.look.is_in_the_cloud
            && !entry.name.to_string_lossy().starts_with('.')
            && kinds.iter().any(|one| kind.eq_ignore_ascii_case(one))
            && entry.look.changed < oldest
    };
    let old = entries(files, folder).into_iter().filter(is_old);
    let old: Vec<PathBuf> = old.map(|entry| folder.join(entry.name)).collect();
    let clean = if old.is_empty() {
        Clean::Nothing("none older than 30 days".to_owned())
    } else {
        Clean::Trash(old.clone())
    };
    let kinds: Vec<String> = kinds.iter().map(|kind| format!(".{kind}")).collect();
    let note = format!(
        "{} older than 30 days — yours: a .zip is as often work as an installer",
        kinds.join(" ")
    );
    Cache { is_strong: true, ..Cache::new(DOWNLOADS, NAME, old, clean, &note) }
}

/// Every shell takes it as one word, as it is.
fn is_word(text: &str) -> bool {
    let is_plain = |one: char| one.is_ascii_alphanumeric() || "+:./-_".contains(one);
    !text.is_empty() && !text.starts_with('-') && text.chars().all(is_plain)
}

/// Digits count as a number, so `10` comes after `9`.
fn by_number(one: &str, other: &str) -> Ordering {
    let (mut one, mut other) = (one, other);
    let digits =
        |text: &str| text.len() - text.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    loop {
        let (left, right) = (digits(one), digits(other));
        if left > 0 && right > 0 {
            let number = |text: &str| text.trim_start_matches('0').to_owned();
            let (first, second) = (number(&one[..left]), number(&other[..right]));
            match first.len().cmp(&second.len()).then_with(|| first.cmp(&second)) {
                Ordering::Equal => (one, other) = (&one[left..], &other[right..]),
                unequal => return unequal,
            }
            continue;
        }
        let (mut left, mut right) = (one.chars(), other.chars());
        match (left.next(), right.next()) {
            (Some(first), Some(second)) if first == second => {
                (one, other) = (left.as_str(), right.as_str());
            }
            (first, second) => return first.cmp(&second),
        }
    }
}

/// Measures one. Blocks: a store has hundreds of thousands of files.
///
/// # Errors
///
/// Nobody wants it any more.
pub fn measured(
    files: &dyn Files,
    os: Os,
    cache: Cache,
    limits: Limits,
    going: Going,
) -> Result<Row, Stopped> {
    if matches!(cache.clean, Clean::Look(_)) {
        return Ok(Row::new(cache, State::Measured));
    }
    for path in &cache.paths {
        let is_folder = files.look_through(path).is_ok_and(|look| look.kind == Kind::Folder);
        let mut first = |_: &[Entry]| ControlFlow::Break(());
        if is_folder && files.reader().list(path, true, &mut first) == Err(Trouble::Refused) {
            let why = match os {
                Os::Mac => "not readable: macOS’s privacy protection",
                Os::Linux | Os::Windows => "not readable",
            };
            return Ok(Row::new(cache, State::Unreadable(why.to_owned())));
        }
    }
    let total = total(files, &cache.paths, limits, going)?;
    let Some(Total { size, frees, is_partial, unreadable, .. }) = total else {
        return Ok(Row::of_size(cache, 0));
    };
    Ok(Row { frees: Some(frees), is_partial, unreadable, ..Row::of_size(cache, size) })
}

/// What goes to the trash, as it is now: the person is asked about these.
/// What isn't there any more is left out.
pub fn items(files: &dyn Files, paths: &[PathBuf], now: Timestamp) -> Vec<Item> {
    let item = |path: &PathBuf| {
        let look = files.look(path).ok()?;
        Some(Item::new(path.clone(), look.identity, now))
    };
    paths.iter().filter_map(item).collect()
}

/// The list as it fills: what was measured stays until its new size is there.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct List {
    rows: Vec<Row>,
    /// As Docker's engine says; `None`: it doesn't answer.
    docker: Option<Docker>,
}

/// What Docker's engine says that each kind of its own takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Docker {
    pub images: u64,
    pub build_cache: u64,
    pub containers: u64,
    pub volumes: u64,
}

/// Rows that a feature gave: `source:simulators:devices`.
pub(crate) const SOURCE: &str = "source:";

impl List {
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    pub fn row(&self, id: &str) -> Option<&Row> {
        self.rows.iter().find(|row| row.cache.id == id)
    }

    /// The caches that are there now, each to be measured.
    pub fn list(&mut self, caches: Vec<Cache>) {
        let new = |cache: Cache| {
            if cache.clean == Clean::Docker {
                return docker_row(cache, self.docker);
            }
            let is_known = |old: &&Row| matches!(old.state, State::Measured | State::Measuring);
            let old = self.row(&cache.id).filter(is_known);
            let old = old.map(|old| (old.size, old.is_partial));
            let (size, is_partial) = old.unwrap_or_default();
            Row { size, is_partial, ..Row::new(cache, State::Measuring) }
        };
        let mut rows: Vec<Row> = caches.into_iter().map(new).collect();
        rows.extend(self.rows.drain(..).filter(|row| row.cache.id.starts_with(SOURCE)));
        self.rows = rows;
    }

    /// One is measured.
    pub fn take(&mut self, row: Row) {
        let Some(old) = self.rows.iter_mut().find(|old| old.cache.id == row.cache.id) else {
            return;
        };
        let command = |row: &Row| match &row.cache.clean {
            Clean::Command { dry_run, .. } => dry_run.clone(),
            _ => None,
        };
        let is_dry_run_typed = old.is_dry_run_typed && command(old) == command(&row);
        *old = Row { is_dry_run_typed, ..row };
    }

    /// One is being measured again.
    pub fn measuring(&mut self, id: &str) {
        if let Some(row) = self.rows.iter_mut().find(|row| row.cache.id == id) {
            row.state = State::Measuring;
        }
    }

    /// All rows of one feature.
    pub fn of_source(&mut self, source: &str, rows: Vec<Row>) {
        let prefix = format!("{SOURCE}{source}:");
        self.rows.retain(|row| !row.cache.id.starts_with(&prefix));
        self.rows.extend(rows);
    }

    pub fn set_docker(&mut self, docker: Option<Docker>) {
        self.docker = docker;
        for row in self.rows.iter_mut().filter(|row| row.cache.clean == Clean::Docker) {
            *row = docker_row(row.cache.clone(), docker);
        }
    }

    /// Its command was typed into a tab.
    pub fn typed(&mut self, id: &str, is_dry_run: bool) {
        if let Some(row) = self.rows.iter_mut().find(|row| row.cache.id == id) {
            row.is_dry_run_typed = is_dry_run;
            if !is_dry_run {
                row.state = State::RanInTab;
            }
        }
    }

    /// `up to 41 GB could go`; `None`: nothing could, as far as is known.
    pub fn could_go(&self) -> Option<String> {
        let rows = self.rows.iter().filter(|row| row.could_go().is_some());
        let up_to = if rows.clone().all(|row| row.cache.takes_all) { "" } else { "up to " };
        let size: u64 = rows.filter_map(Row::could_go).sum();
        (size > 0).then(|| format!("{up_to}{} could go", text::size(size)))
    }

    /// What the rows take of this disk together: not what lies in Docker's own,
    /// and not the folder that several of them are in.
    pub fn listed(&self) -> u64 {
        let is_own = |row: &&Row| row.cache.clean != Clean::Docker && row.cache.id != SEVERAL;
        self.rows.iter().filter(is_own).filter_map(|row| row.size).sum()
    }

    /// What the warning about little room names: the three that take most.
    pub fn suggestions(&self) -> Vec<&Row> {
        let mut rows: Vec<&Row> = self.rows.iter().filter(|row| row.could_go().is_some()).collect();
        rows.sort_by_key(|row| std::cmp::Reverse(row.size));
        rows.truncate(3);
        rows
    }
}

fn docker_row(cache: Cache, docker: Option<Docker>) -> Row {
    let Some(docker) = docker else {
        let why = "the engine hasn’t answered".to_owned();
        return Row::new(cache, State::Unreadable(why));
    };
    let size = match &*cache.id {
        "docker-build" => docker.build_cache,
        "docker-images" => docker.images,
        "docker-containers" => docker.containers,
        _ => docker.volumes,
    };
    Row::of_size(cache, size)
}

#[cfg(test)]
mod tests;
