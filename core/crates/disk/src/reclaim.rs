//! What may go to the trash, what may be deleted, and why everything else may
//! not.
//!
//! - Never: the disk's root, the home folder and what lies directly in it, a
//!   checkout or a folder that holds one, a repository, what keeps state, a
//!   link, another disk, the system's own.
//! - In a checkout: only a folder that a rule names Build output or
//!   Dependencies, whole, that Git ignores and tracks nothing in.
//! - In a repository that the app doesn't know: nothing.
//! - Elsewhere: what the person picked, a large one with its name typed.
//!
//! Then what goes on in it now. What couldn't be read counts as a reason.

use std::borrow::Cow;
use std::path::{Component, Path, PathBuf};

use jiff::{SignedDuration, Timestamp};

use crate::classify::{Inside, is_plain};
use crate::place::{Facts, Known, Place};
use crate::rules::Class;
use crate::system::{Kind, Os};
use crate::text;
use crate::tree::Identity;

/// A listing older than this is read again before anything goes.
pub const LISTED_FOR: SignedDuration = SignedDuration::from_mins(10);
/// So long it counts what was running in a folder.
pub const READ_FOR: SignedDuration = SignedDuration::from_secs(15);
/// One that no rule knows, of this size, has its name typed.
const NAME_TYPED_FROM: u64 = 1_000_000_000;
/// More than so many at once, and their number is typed.
const COUNT_TYPED_ABOVE: usize = 10;

/// Something that was listed and may go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub path: PathBuf,
    /// What it was when it was listed: only the same thing goes.
    pub identity: Identity,
    /// Not all of it was seen.
    pub is_unread: bool,
    /// As it was listed; `None`: it wasn't classed.
    pub class: Option<Class>,
    /// A rule names this folder itself, not one that it lies in.
    pub is_ruled: bool,
    /// `cargo build`, as its rule says.
    pub comes_back: Option<&'static str>,
    pub size: Option<u64>,
    /// When it was listed.
    pub listed: Timestamp,
}

impl Item {
    pub fn new(path: PathBuf, identity: Identity, listed: Timestamp) -> Self {
        Self {
            path,
            identity,
            is_unread: false,
            class: None,
            is_ruled: false,
            comes_back: None,
            size: None,
            listed,
        }
    }

    pub fn name(&self) -> String {
        text::name(&self.path)
    }
}

/// What goes on in a folder, as the app knows it from Activity, Docker and
/// Terraform.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Live {
    pub at: Timestamp,
    /// `vite (pid 4242)`, each that runs in it or has a file of it open.
    /// `None`: they couldn't be read in time.
    pub processes: Option<Vec<String>>,
    /// The containers that have it mounted, or a folder around it.
    pub mounted_by: Vec<String>,
    /// Why it isn't known what mounts it: `Docker is still connecting`.
    pub mounts_unknown: Option<String>,
    /// Something writes Terraform's state in its checkout: `an apply of “prod”`.
    pub writes: Option<String>,
}

impl Live {
    /// Nothing goes on in it.
    pub fn quiet(at: Timestamp) -> Self {
        Self {
            at,
            processes: Some(Vec::new()),
            mounted_by: Vec::new(),
            mounts_unknown: None,
            writes: None,
        }
    }
}

/// Where it was listed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// A scan of this folder.
    Folders {
        root: PathBuf,
        volume: Option<u64>,
        /// The scan came to a bound.
        is_partial: bool,
    },
    /// The list of the tools' caches.
    Caches,
}

/// A listing or a reading that is no older than `most`. One from the future is
/// of a clock that was set, and counts as old.
pub(crate) fn is_fresh(at: Timestamp, now: Timestamp, most: SignedDuration) -> bool {
    let age = now.duration_since(at);
    age <= most && age >= -SignedDuration::from_secs(1)
}

fn names(path: &Path) -> Vec<Cow<'_, str>> {
    let name = |part| match part {
        Component::Normal(name) => Some(name.to_string_lossy()),
        _ => None,
    };
    path.components().filter_map(name).collect()
}

/// The system's own folders, by their names from the disk's root on. macOS
/// guards its own.
fn is_the_systems(os: Os, names: &[Cow<'_, str>]) -> bool {
    let name = |at: usize| names.get(at).map(|name| name.to_lowercase()).unwrap_or_default();
    match os {
        Os::Mac => false,
        Os::Linux => {
            const OWN: [&str; 14] = [
                "bin", "boot", "dev", "etc", "lib", "lib32", "lib64", "libx32", "nix", "proc",
                "sbin", "snap", "sys", "usr",
            ];
            names.len() <= 1
                || OWN.contains(&&*name(0))
                || name(0) == "var" && matches!(&*name(1), "lib" | "log" | "cache" | "spool")
        }
        Os::Windows => {
            const OWN: [&str; 8] = [
                "windows",
                "program files",
                "program files (x86)",
                "programdata",
                "$recycle.bin",
                "system volume information",
                "recovery",
                "boot",
            ];
            OWN.contains(&&*name(0)) || name(0) == "users" && names.len() <= 2
        }
    }
}

/// Where apps keep what is kept nowhere else: these folders' own folders are
/// each one app's.
fn is_an_apps(os: Os, path: &Path, home: &Path) -> bool {
    let Some(folder) = path.parent() else { return false };
    if os == Os::Mac {
        return folder.file_name().is_some_and(|name| name == "Library");
    }
    let Ok(from_home) = folder.strip_prefix(home) else { return false };
    let names = names(from_home);
    let names: Vec<&str> = names.iter().map(|name| &**name).collect();
    match os {
        Os::Linux => matches!(
            names[..],
            [".config" | ".local" | ".var"] | [".local", "share" | "state"] | [".var", "app"]
        ),
        _ => {
            let is = |at: usize, all: &[&str]| {
                names
                    .get(at)
                    .is_some_and(|name| all.iter().any(|one| name.eq_ignore_ascii_case(one)))
            };
            is(0, &["AppData"])
                && match names.len() {
                    1 => true,
                    2 => is(1, &["Local", "LocalLow", "Roaming"]),
                    3 => is(1, &["Local"]) && is(2, &["Packages"]),
                    _ => false,
                }
        }
    }
}

/// Names of what is a person's or a tool's own, in any capitals.
fn keeps_state(name: &str) -> bool {
    const STATE: [&str; 17] = [
        ".ssh",
        ".gnupg",
        ".kube",
        ".aws",
        ".azure",
        ".gcloud",
        ".config",
        ".claude",
        ".codex",
        ".docker",
        ".terraform",
        ".git",
        "keychains",
        "keyrings",
        ".password-store",
        ".mozilla",
        ".thunderbird",
    ];
    const ENDINGS: [&str; 6] =
        [".tfstate", ".tfstate.backup", ".keychain", ".keychain-db", ".photoslibrary", ".db"];
    let name = name.to_lowercase();
    STATE.contains(&&*name)
        || name.starts_with(".env")
        || name.contains(".sqlite")
        || ENDINGS.iter().any(|ending| name.ends_with(ending))
}

/// The rules of one system, for one listing.
#[derive(Debug, Clone, Copy)]
pub struct Policy<'a> {
    pub os: Os,
    pub known: &'a Known,
    pub source: &'a Source,
}

impl Policy<'_> {
    /// Why it isn't offered; `None`: the person may be asked.
    pub fn refusal(&self, item: &Item, facts: &Facts) -> Option<String> {
        self.never(item, facts).or_else(|| match self.source {
            Source::Caches => match self.known.place(&item.path, facts) {
                Place::Outside => None,
                Place::Checkout(checkout) => Some(format!(
                    "“{}” is inside the checkout “{}”: scan the checkout to see it by rule.",
                    item.name(),
                    text::name(&checkout)
                )),
                Place::Repository(repository) => {
                    Some(unknown_repository(&item.name(), &repository))
                }
            },
            Source::Folders { root, volume, is_partial } => {
                self.of_a_scan(item, facts, (root, *volume, *is_partial))
            }
        })
    }

    fn never(&self, item: &Item, facts: &Facts) -> Option<String> {
        let (path, home, os) = (&*item.path, &*self.known.home, self.os);
        let name = item.name();
        let (trash, identity) = (os.trash(), facts.identity());
        const REMOVE: &str = "Remove Worktree… is the way to remove one.";
        if path.parent().is_none() {
            return Some(format!("The disk’s root is never moved to the {trash}."));
        }
        if !is_plain(path) {
            return Some(format!("“{name}” isn’t given by a plain path: never moved."));
        }
        if self.known.holds_home(path, facts) {
            return Some(format!("Your home folder is never moved to the {trash}."));
        }
        // As it is written, and where that leads: through a link, or by a short
        // name, one of these looks like any other.
        let real = facts.real(path);
        let real = real.as_deref().unwrap_or(path);
        let (given, real_names) = (names(path), names(real));
        let is_volume = |names: &[Cow<'_, str>]| names.len() == 2 && names[0] == "Volumes";
        if os == Os::Mac && (is_volume(&given) || is_volume(&real_names)) {
            return Some(format!("“{name}” is a volume: eject it in Finder, never the Trash."));
        }
        if is_the_systems(os, &given) || is_the_systems(os, &real_names) {
            return Some(format!("“{name}” is {}’s own: never moved to the {trash}.", os.name()));
        }
        if self.known.is_the_homes(path, facts) {
            return Some(format!(
                "“{name}” is one of your home folder’s own: a scan can open it, not take it whole."
            ));
        }
        if self.known.itself(path, identity).is_some() {
            return Some(format!("“{name}” is a checkout Overterm knows: {REMOVE}"));
        }
        if let Some(checkout) = self.known.inside(path, identity) {
            let checkout = text::name(checkout);
            return Some(format!("“{name}” holds the checkout “{checkout}”: {REMOVE}"));
        }
        if name.eq_ignore_ascii_case(".git") {
            return Some(format!(
                "“.git” is a repository’s history: it is never moved to the {trash}."
            ));
        }
        if facts.has_git {
            return Some(format!(
                "“{name}” is a git repository — its history and any uncommitted work would go with \
                 it. Overterm never moves one to the {trash}; {} can, if you mean to.",
                os.files()
            ));
        }
        if keeps_state(&name) {
            return Some(format!(
                "“{name}” keeps state — credentials, history or data kept nowhere else: never \
                 moved to the {trash} here."
            ));
        }
        // The list of caches names some of these folders itself.
        let is_an_apps = is_an_apps(os, path, home) || is_an_apps(os, real, self.known.real_home());
        if (os == Os::Mac || *self.source != Source::Caches) && is_an_apps {
            let folder = path.parent().map(text::name).unwrap_or_default();
            return Some(format!(
                "“{name}” is one of the folders in “{folder}”: apps keep their state there."
            ));
        }
        let Some(look) = facts.look else {
            return Some(format!("“{name}” isn’t there any more: Scan Again."));
        };
        if look.kind == Kind::Link {
            return Some(format!("“{name}” is a link: what it points at is not here."));
        }
        if facts.is_mount {
            return Some(format!(
                "“{name}” is another volume mounted here: eject it, never the {trash}."
            ));
        }
        if facts.is_package {
            return Some(format!(
                "macOS shows “{name}” as one item (a package): Reveal in Finder to decide about it \
                 there."
            ));
        }
        if facts.folder.is_none() {
            return Some(format!("Where “{name}” really is couldn’t be read: Scan Again."));
        }
        None
    }

    fn of_a_scan(
        &self,
        item: &Item,
        facts: &Facts,
        (root, volume, is_partial): (&Path, Option<u64>, bool),
    ) -> Option<String> {
        let name = item.name();
        let is_in = item.path != root && item.path.starts_with(root);
        if !is_in {
            return Some("Only what the scan listed is offered.".to_owned());
        }
        let own = facts.identity().map(|identity| identity.volume);
        if volume.is_some() && own != volume {
            return Some(format!("“{name}” is on another volume than the scan’s folder."));
        }
        if is_partial {
            return Some(
                "The scan stopped at its bound: Scan Again before moving anything.".to_owned(),
            );
        }
        if item.is_unread {
            return Some(format!("Not all of “{name}” was read: what it holds isn’t known."));
        }
        match self.known.place(&item.path, facts) {
            Place::Outside => None,
            Place::Checkout(checkout) => self.class_refusal(item, facts, &checkout),
            Place::Repository(repository) => Some(unknown_repository(&name, &repository)),
        }
    }

    /// In a checkout: what a rule names, and only the whole of it.
    pub(crate) fn class_refusal(
        &self,
        item: &Item,
        facts: &Facts,
        checkout: &Path,
    ) -> Option<String> {
        let name = item.name();
        let checkout = format!("the checkout “{}”", text::name(checkout));
        let (trash, reveal) = (self.os.trash(), self.os.reveal());
        if !facts.is_folder() {
            return Some(format!(
                "“{name}” is a file in {checkout}: only a folder a rule recognises as build output \
                 or dependencies goes to the {trash} here."
            ));
        }
        Some(match item.class {
            Some(Class::Build | Class::Dependencies) if item.is_ruled => return None,
            Some(Class::Build | Class::Dependencies) => format!(
                "“{name}” is part of a folder a rule recognises: move that whole folder, or \
                 nothing — a part of it is not offered."
            ),
            Some(Class::Source) => format!(
                "Git tracks files in “{name}”: it is source, never moved to the {trash} here."
            ),
            Some(Class::State) => format!(
                "“{name}” keeps state — data kept nowhere else: never moved to the {trash}."
            ),
            Some(Class::Cache) => format!(
                "“{name}” is a tool’s cache inside {checkout}: the tool clears it as it needs — \
                 {reveal}."
            ),
            Some(Class::NotRecognised) => format!(
                "No rule recognises “{name}” as build output or dependencies — a rule needs its \
                 marker beside it and git ignoring it: {reveal}."
            ),
            None => format!(
                "“{name}” in {checkout} isn’t classed — scan the checkout itself (its row in \
                 Checkouts), or Measure Again if git wasn’t read."
            ),
        })
    }

    /// Why it isn't deleted for good; `None`: the person may be asked. Only
    /// build output of a known checkout is: no network brings it back, and
    /// nobody needs one.
    pub fn delete_refusal(&self, item: &Item, facts: &Facts) -> Option<String> {
        if let Some(why) = self.refusal(item, facts) {
            return Some(why);
        }
        let name = item.name();
        let trash = self.os.trash();
        let is_known = matches!(self.source, Source::Folders { .. })
            && self.known.place(&item.path, facts).checkout().is_some();
        if !is_known {
            return Some(format!(
                "Only build output inside a checkout Overterm knows is deleted permanently: \
                 “{name}” goes to the {trash}, or nowhere."
            ));
        }
        match item.class {
            Some(Class::Build) if item.is_ruled => None,
            Some(Class::Dependencies) => Some(format!(
                "“{name}” is dependencies: an install brings them back only with the network — \
                 Move to {trash}, never a permanent delete."
            )),
            _ => Some(format!(
                "Only a folder a rule recognises as build output is deleted permanently: Move to \
                 {trash} is the way for “{name}”."
            )),
        }
    }

    /// What has to be typed before these go together: a large one's name that
    /// no rule knows; the checkout's, for dependencies where a tab is open and
    /// for anything in one that the person marked as production; their number,
    /// when they are many or several and one of them asks. The checkouts with a
    /// tab and those marked are [`Known`] too, so that one is found by whichever
    /// path it is given.
    pub fn typed(
        &self,
        items: &[(Item, Place)],
        with_a_tab: &Known,
        production: &Known,
    ) -> Option<String> {
        let count = || format!("{} folders", items.len());
        if items.len() > COUNT_TYPED_ABOVE {
            return Some(count());
        }
        let asks = |(item, place): &(Item, Place)| {
            let Some(checkout) = place.checkout() else {
                let is_large = item.size.is_none_or(|size| size >= NAME_TYPED_FROM);
                let is_scanned = matches!(self.source, Source::Folders { .. });
                return (is_scanned && is_large).then(|| item.name());
            };
            let is_among = |others| self.known.is_among(checkout, others);
            let is_open = item.class == Some(Class::Dependencies) && is_among(with_a_tab);
            (is_open || is_among(production)).then(|| text::name(checkout))
        };
        let first = items.iter().find_map(asks)?;
        Some(if items.len() == 1 { first } else { count() })
    }
}

fn unknown_repository(name: &str, repository: &Path) -> String {
    format!(
        "“{name}” is inside “{}”, a git repository Overterm doesn’t know: open it in a tab and scan \
         it from Checkouts — then its build output and dependencies go by rule.",
        text::name(repository)
    )
}

fn first_few(names: &[String]) -> String {
    let few: Vec<String> = names.iter().take(3).map(|name| text::shown(name)).collect();
    few.join(", ") + if names.len() > 3 { ", …" } else { "" }
}

/// Why what goes on in it keeps it there. Not read is a reason, never "nothing".
pub fn live_refusal(name: &str, live: Option<&Live>) -> Option<String> {
    let unread = || format!("What runs in “{name}” couldn’t be read in time: try again.");
    let Some(live) = live else { return Some(unread()) };
    let Some(processes) = &live.processes else { return Some(unread()) };
    if !processes.is_empty() {
        let run = if processes.len() == 1 {
            "1 process runs".to_owned()
        } else {
            format!("{} processes run", processes.len())
        };
        let named = first_few(processes);
        return Some(format!("“{name}” is not offered: {run} in it — {named}. Show in Activity."));
    }
    if !live.mounted_by.is_empty() {
        let named = first_few(&live.mounted_by);
        return Some(format!(
            "A container mounts “{name}”: {named} — stop it on the Docker page first."
        ));
    }
    if let Some(why) = &live.mounts_unknown {
        return Some(format!("What mounts “{name}” isn’t known — {why}."));
    }
    let write = live.writes.as_ref()?;
    Some(format!("A terraform write runs in its checkout ({write}): wait for it to end."))
}

/// Why a repository in it, or one that may be, keeps it there.
pub fn repository_refusal(name: &str, inside: &Inside, os: Os) -> Option<String> {
    if let Some(first) = inside.found.first() {
        let more = match inside.found.len() {
            1 => String::new(),
            count => format!(" and {} more", count - 1),
        };
        return Some(format!(
            "“{name}” holds a git repository — {first}{more} — its history and any unpushed work \
             would go with it."
        ));
    }
    (!inside.is_complete).then(|| {
        format!(
            "“{name}” couldn’t be looked through whole for a repository inside it: {} can move \
             it, if you mean to.",
            os.files()
        )
    })
}

#[cfg(test)]
mod tests;
