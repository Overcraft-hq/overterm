//! What agents read: plain text, a few kilobytes of it, with the secrets out.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use jiff::Timestamp;

use super::Request;
use crate::census::Reading;
use crate::checkout::{Checkout, Figures};
use crate::question::Left;
use crate::reclaim::Item;
use crate::rules::Class;
use crate::space::{Level, Line, Volume};
use crate::system::Os;
use crate::text::{self, short_size as size};

/// What the server hands back. Only [`ForAgents`] makes one, so that nothing
/// leaves with a secret in it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub struct Answer {
    text: String,
    is_error: bool,
}

impl Answer {
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The call didn't do what was asked.
    pub fn is_error(&self) -> bool {
        self.is_error
    }
}

/// How a text is handed to an agent.
pub(super) struct ForAgents {
    /// Any text with the credentials in it hidden.
    pub(super) hide: Box<dyn Fn(&str) -> String + Send + Sync>,
    /// Said as `~`.
    pub(super) home: PathBuf,
}

/// Every answer ends with it: nothing that an agent asked removed anything.
const READ_ONLY: &str =
    "Nothing here was removed. Ask the person to free space: the Disk page offers it.";

/// The classes that are listed by folder, with how each comes back.
const LISTED: [(Class, &str); 4] = [
    (Class::Build, "Build output (a build makes it again)"),
    (Class::Dependencies, "Dependencies (an install downloads them again, needs the network)"),
    (Class::Cache, "Cache (the tool makes it again as it needs it)"),
    (Class::NotRecognised, "Other, not recognised (nothing says it comes back)"),
];

/// A folder in an answer.
struct Listed {
    /// From the checkout on.
    path: String,
    class: Class,
    size: u64,
    frees: Option<u64>,
}

/// The folders that rules name, none that lies in another of them, and the
/// largest that no rule knows.
fn folders(reading: &Reading, others: &HashSet<PathBuf>) -> Vec<Listed> {
    let (scan, classes) = (&reading.scan, &reading.classes);
    let is_offered =
        |class: Class| matches!(class, Class::Build | Class::Dependencies | Class::Cache);
    let is_of_another = |path: &Path| path.ancestors().any(|folder| others.contains(folder));
    let is_in_one = |path: &Path| {
        let above = path.ancestors().skip(1).take_while(|folder| *folder != scan.path);
        above
            .filter_map(|folder| classes.of(folder))
            .any(|class| is_offered(class) || class == Class::State)
    };
    let ruled = classes
        .by_path
        .iter()
        .filter(|(path, class)| is_offered(**class) && !is_in_one(path) && !is_of_another(path));
    let mut all: Vec<(PathBuf, Class)> =
        ruled.map(|(path, class)| (path.clone(), *class)).collect();
    let report = reading.report(others);
    let unknown = report.rows.iter().filter(|row| row.class == Class::NotRecognised);
    let unknown = unknown.flat_map(|row| &row.folders);
    all.extend(unknown.map(|path| (scan.path.join(path), Class::NotRecognised)));
    let listed = |(path, class): (PathBuf, Class)| {
        let folder = scan.folder(&path)?;
        let path = crate::report::relative(&path, &scan.path);
        let frees = scan.is_whole().then(|| folder.frees());
        Some(Listed { path, class, size: folder.size, frees })
    };
    let mut listed: Vec<Listed> = all.into_iter().filter_map(listed).collect();
    listed.sort_by(|one, other| other.size.cmp(&one.size).then_with(|| one.path.cmp(&other.path)));
    listed
}

impl ForAgents {
    /// Characters: a few kilobytes are what an agent reads.
    pub(super) const LONGEST: usize = 8_000;

    fn out(&self, said: &str, is_error: bool) -> Answer {
        let mut text = (self.hide)(said);
        if let Some((at, _)) = text.char_indices().nth(Self::LONGEST) {
            text.truncate(at);
            text.push_str(&format!(
                "\n… cut at {} characters.",
                text::grouped(Self::LONGEST as u64)
            ));
        }
        Answer { text, is_error }
    }

    /// Why a call is refused.
    pub(super) fn refused(&self, why: &str) -> Answer {
        self.out(why, true)
    }

    /// The pane that calls is in no window any more.
    pub(super) fn for_no_pane(&self) -> Answer {
        self.refused(
            "The disk_ tools answer for the pane you run in, and this call came from none Overterm \
             knows (a pane closed since).",
        )
    }

    pub(super) fn not_in_a_checkout(&self) -> Answer {
        self.refused(
            "Your tab isn’t in a checkout Overterm knows: disk_free still says the volume’s room.",
        )
    }

    /// `note`: what its tab says of a command that failed for want of room.
    pub(super) fn room(
        &self,
        volume: Option<&Volume>,
        line: Option<Line>,
        note: Option<&str>,
    ) -> Answer {
        let Some(Volume { name, space, .. }) = volume else {
            let said = "The volume your checkout is on couldn’t be read just now: ask again in a \
                        moment.\n";
            return self.out(&format!("{said}{READ_ONLY}"), false);
        };
        let name = name.as_deref().map(|name| format!("{}: ", text::shown(name)));
        let mut room = name.unwrap_or_default();
        room.push_str(&format!("{} available of {}", size(space.available), size(space.total)));
        if let Some(purgeable) = space.purgeable() {
            room.push_str(&format!(" (about {} of it purgeable)", size(purgeable)));
        }
        room.push('.');
        if let Some(line) = line {
            let at = format!("{} GB", line.gigabytes);
            room.push_str(&match line.level(space.available) {
                Level::Enough => format!(" Above the low-space line ({at})."),
                Level::Low => format!(" Under the low-space line ({at})."),
                Level::Critical => format!(
                    " Under half the low-space line ({at}): builds and installs may fail with \"No \
                     space left on device\"."
                ),
            });
        }
        let note = note.unwrap_or("no command here has failed for want of space.");
        let said = format!(
            "{room}\nThis tab: {note}\ndisk_checkout says what in your checkout a build or an \
             install brings back. {READ_ONLY}"
        );
        self.out(&said, false)
    }

    /// `None`: it isn't read yet. `known`: every checkout, of which those that
    /// lie in this one aren't its own. `is_reading`: a newer one comes.
    pub(super) fn checkout(
        &self,
        top: &Path,
        reading: Option<&Reading>,
        known: &[Checkout],
        (inside, limit): (&str, usize),
        is_reading: bool,
    ) -> Answer {
        let name = text::name(top);
        let Some(reading) = reading else {
            let said = format!(
                "{name} is still being measured — it has many files, or the disk is slow: ask \
                 again in a moment. Until then, folders a build or an install makes are the usual \
                 place to look.\n{READ_ONLY}"
            );
            return self.out(&said, false);
        };
        let others = others(known, &reading.scan.path);
        let report = reading.report(&others);
        let mut head = format!("{name}: ");
        if report.is_partial {
            head.push_str(&format!(
                "≥ {} — the read stopped at its bound: at least this much, and what removing it \
                 frees isn’t known.",
                size(report.size)
            ));
        } else if let Some(frees) = report.frees {
            let (all, frees) = (size(report.size), size(frees));
            head.push_str(&format!("{all}, removing it all frees about {frees}."));
        } else {
            head.push_str(&format!(
                "{}; what removing it all frees isn’t known (other checkouts inside it, or too \
                 many shared files).",
                size(report.size)
            ));
        }
        let age = Timestamp::now().duration_since(reading.scan.at).as_secs();
        if age >= 5 {
            head.push_str(&format!(" Read {age} s ago."));
        }
        if is_reading {
            head.push_str(" Being measured again now.");
        }
        let mut lines = vec![head];
        let mut folders = folders(reading, &others);
        if !inside.is_empty() {
            let is_in = |path: &str| Path::new(path).starts_with(inside);
            folders.retain(|folder| is_in(&folder.path));
            lines.push(format!("Only what is inside {}/:", text::shown(inside)));
        }
        let mut left = limit.clamp(1, Request::MOST);
        for (class, title) in LISTED {
            let mine: Vec<&Listed> = folders.iter().filter(|one| one.class == class).collect();
            if mine.is_empty() || left == 0 {
                continue;
            }
            let said: Vec<String> = mine.iter().take(left).map(|one| said(one)).collect();
            left -= said.len();
            let more = mine.len() - said.len();
            let more = if more > 0 { format!("; and {more} more") } else { String::new() };
            lines.push(format!("{title}: {}{more}", said.join("; ")));
        }
        if inside.is_empty() {
            let source = report.size_of(Class::Source);
            if source > 0 {
                lines.push(format!("Source and git: {}", size(source)));
            }
            let other = report.size_of(Class::NotRecognised);
            if other > 0 && !folders.iter().any(|one| one.class == Class::NotRecognised) {
                lines.push(format!("Other, not recognised: {}", size(other)));
            }
        } else if folders.is_empty() {
            let none = "No build output, dependencies or caches Overterm recognises there.";
            lines.push(none.to_owned());
        }
        lines.push(READ_ONLY.to_owned());
        self.out(&lines.join("\n"), false)
    }

    /// `rows`: each worktree of `repository` with what is known of its size.
    pub(super) fn worktrees(
        &self,
        repository: &str,
        rows: &[(&Checkout, Option<Figures>)],
        yours: &Path,
        now: Timestamp,
    ) -> Answer {
        if rows.is_empty() {
            let said = "Your checkout isn’t one Overterm knows as a repository’s worktree: no \
                        worktrees to list.\n";
            return self.out(&format!("{said}{READ_ONLY}"), false);
        }
        let row = |(checkout, figures): &(&Checkout, Option<Figures>)| {
            let mut marks = Vec::new();
            if checkout.is_main {
                marks.push("main checkout".to_owned());
            }
            if checkout.path == yours {
                marks.push("yours".to_owned());
            }
            if let Some(agent) = &checkout.agent {
                marks.push(format!("made by {}", text::shown(agent)));
            }
            let mut said = checkout.name();
            if !marks.is_empty() {
                said.push_str(&format!(" ({})", marks.join(", ")));
            }
            match figures {
                None => said.push_str(": not measured yet"),
                Some(figures) => {
                    let at_least = if figures.is_partial { "≥ " } else { "" };
                    said.push_str(&format!(": {at_least}{}", size(figures.size)));
                    if let Some(frees) = figures.frees {
                        said.push_str(&format!(", frees about {}", size(frees)));
                    }
                }
            }
            if let Some(changed) = figures.as_ref().and_then(|figures| figures.changed) {
                let days = now.duration_since(changed).as_hours() / 24;
                said.push_str(&match days {
                    ..=0 => ", used today".to_owned(),
                    1 => ", used yesterday".to_owned(),
                    days => format!(", used {days} d ago"),
                });
            }
            if let Some(why) = &checkout.merged {
                said.push_str(&format!(", merged ({})", text::shown(why)));
            }
            let is_open = !checkout.tabs.is_empty();
            said + if is_open { ", a tab is open in it" } else { ", no tab open" }
        };
        let mut lines = vec![format!("Worktrees of {repository} ({}):", rows.len())];
        lines.extend(rows.iter().map(row));
        lines.push(format!(
            "The repository’s .git is counted once, with the main checkout. Removing a worktree is \
             the person’s: Remove Worktree… in Overterm, asked. {READ_ONLY}"
        ));
        self.out(&lines.join("\n"), false)
    }

    /// What moved, and what didn't and why.
    pub(super) fn moved(&self, checkout: &Path, moved: &[Item], left: &[Left]) -> Answer {
        let trash = Os::HERE.trash();
        let mut lines = Vec::new();
        if moved.is_empty() {
            lines.push(format!("Nothing was moved to the {trash}."));
        } else {
            lines.push(format!(
                "Moved to the {trash} (the person can put them back until it is emptied; nothing \
                 is freed until then):"
            ));
        }
        lines.extend(moved.iter().map(|item| {
            let of = item.size.map(|bytes| format!(" — {}", size(bytes)));
            format!(
                "• {}/{}",
                crate::report::relative(&item.path, checkout),
                of.unwrap_or_default()
            )
        }));
        if !left.is_empty() {
            lines.push("Not moved:".to_owned());
        }
        lines.extend(left.iter().map(|one| {
            let why = self.without_paths(&one.why, checkout);
            format!("• {}/: {why}", crate::report::relative(&one.path, checkout))
        }));
        lines.push(
            "Nothing was deleted permanently; only the person deletes, on the Disk page."
                .to_owned(),
        );
        self.out(&lines.join("\n"), moved.is_empty())
    }

    /// A reason as an agent may read it: its checkout's own paths from there
    /// on, the home folder as `~`.
    pub(super) fn without_paths(&self, why: &str, checkout: &Path) -> String {
        let mut said = why.to_owned();
        for (path, instead) in [(checkout, "."), (&*self.home, "~")] {
            let path = path.to_string_lossy();
            if path.len() > 1 {
                let inside = format!("{path}{}", std::path::MAIN_SEPARATOR);
                said = said.replace(&inside, if instead == "." { "" } else { "~/" });
                said = said.replace(&*path, instead);
            }
        }
        said
    }
}

/// The other checkouts that lie in this one.
pub(super) fn others(known: &[Checkout], top: &Path) -> HashSet<PathBuf> {
    let paths = known.iter().map(|checkout| &checkout.path);
    paths.filter(|path| path.starts_with(top) && *path != top).cloned().collect()
}

/// `web/node_modules/ 3.9 GB — frees about 600 MB, …`
fn said(folder: &Listed) -> String {
    let mut said = format!("{}/ {}", folder.path, size(folder.size));
    let less = folder.frees.map_or(0, |frees| folder.size.saturating_sub(frees));
    if let Some(frees) = folder.frees.filter(|_| u128::from(less) * 20 > u128::from(folder.size)) {
        said.push_str(&format!(
            " — frees about {}, the rest is shared with files outside it (a package store, clones)",
            size(frees)
        ));
    }
    said
}
