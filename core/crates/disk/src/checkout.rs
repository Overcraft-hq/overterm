//! A checkout that Overterm knows, and what its reading says of it.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};

use jiff::{SignedDuration, Timestamp};

use crate::classify::Classes;
use crate::filter::{Flag, Subject};
use crate::report::{Known, Report};
use crate::rules::Class;
use crate::text;
use crate::tree::Scan;

/// What the windows say of a checkout: their tabs' own and every worktree that
/// their repositories list. None is found by looking through the disk.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Checkout {
    /// Where it really is.
    pub path: PathBuf,
    /// Its repository's main checkout: what it is grouped by.
    pub repository: PathBuf,
    pub branch: Option<String>,
    pub is_main: bool,
    /// The titles of the tabs in it.
    pub tabs: Vec<String>,
    /// The tab groups that those are in.
    pub tab_groups: Vec<String>,
    /// Why its branch counts as merged.
    pub merged: Option<String>,
    /// The agent that made it or works in it: `Claude`.
    pub agent: Option<String>,
    /// Something works in one of its tabs.
    pub is_running: bool,
    /// A window lists it among its worktrees, and can remove it.
    pub is_removable: bool,
}

/// So long nothing changed in one that is idle.
const IDLE: SignedDuration = SignedDuration::from_hours(30 * 24);

impl Checkout {
    /// Its branch, or its folder's name.
    pub fn name(&self) -> String {
        self.branch.as_deref().map_or_else(|| text::name(&self.path), text::shown)
    }

    pub fn repository_name(&self) -> String {
        text::name(&self.repository)
    }

    /// Its tab, that it is merged, its agent.
    pub fn place(&self) -> String {
        let mut parts = vec![match &self.tabs[..] {
            [] => "no tab".to_owned(),
            [tab] => format!("“{}”", text::shown(tab)),
            [tab, more @ ..] => format!("“{}” +{}", text::shown(tab), more.len()),
        }];
        if self.merged.is_some() {
            parts.push("merged".to_owned());
        }
        if let Some(agent) = &self.agent {
            parts.push(format!("agent: {agent}"));
        }
        parts.join(" · ")
    }

    /// Said, and never acted on.
    pub fn is_idle(&self, figures: Option<&Figures>, now: Timestamp) -> bool {
        let changed = figures.and_then(|figures| figures.changed);
        self.tabs.is_empty() && changed.is_some_and(|changed| now.duration_since(changed) > IDLE)
    }

    /// Why removing it isn't offered here. The window's own removal refuses the
    /// same.
    pub fn cant_be_removed(&self) -> Option<String> {
        let name = self.name();
        if self.is_main {
            return Some(format!(
                "“{name}” is its repository’s main checkout: Remove Worktree… is for its worktrees"
            ));
        }
        if !self.tabs.is_empty() {
            let tabs = if self.tabs.len() == 1 { "tab" } else { "tabs" };
            return Some(format!("Close its {tabs} first: {} open in “{name}”", self.tabs.len()));
        }
        (!self.is_removable).then(|| {
            format!(
                "No window shows “{}”: remove it from a window of that repository",
                self.repository_name()
            )
        })
    }

    pub fn subject(&self, figures: Option<&Figures>, now: Timestamp) -> Subject {
        let mut flags = BTreeSet::new();
        let mut set = |flag, is_so: bool| {
            if is_so {
                flags.insert(flag);
            }
        };
        set(Flag::Idle, self.is_idle(figures, now));
        set(Flag::Merged, self.merged.is_some());
        set(Flag::Running, self.is_running);
        if let Some(figures) = figures {
            let shared = figures.shared().unwrap_or(0);
            set(Flag::Shared, u128::from(shared) * 20 > u128::from(figures.size));
            set(Flag::Regenerable, figures.regenerable() > 0);
            set(Flag::Stale, figures.is_stale);
            set(Flag::Partial, figures.is_partial);
        }
        let classes = figures.map(|figures| figures.by_class.keys().copied().collect());
        Subject {
            name: format!("{} {}", self.name(), self.repository_name()),
            path: self.path.to_string_lossy().into_owned(),
            flags,
            classes: classes.unwrap_or_default(),
            size: figures.map(|figures| figures.size),
        }
    }
}

/// The agent that made a checkout, by its path: Claude Code puts its own under
/// `.claude/worktrees`.
pub fn made_by(path: &Path) -> Option<&'static str> {
    let names: Vec<_> = path.iter().collect();
    let is_theirs = names.windows(2).any(|two| two[0] == ".claude" && two[1] == "worktrees");
    is_theirs.then_some("Claude")
}

/// A checkout with those inside it, as one reading saw them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Whole {
    pub size: u64,
    pub frees: Option<u64>,
    pub others: BTreeSet<PathBuf>,
}

/// A checkout's sizes. Another that Overterm knows and that lies in it is left
/// out: it has its own.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Figures {
    pub size: u64,
    /// What removing it frees. `None`: not known; not all of it was seen, or
    /// another checkout lies in it.
    pub frees: Option<u64>,
    pub is_partial: bool,
    /// Only what there is something of.
    pub by_class: BTreeMap<Class, u64>,
    pub files: u64,
    /// When the newest file in it was changed.
    pub changed: Option<Timestamp>,
    /// Something changed since it was read.
    pub is_stale: bool,
    pub whole: Option<Whole>,
    /// It is of an earlier run, read then.
    pub kept: Option<Timestamp>,
}

impl Figures {
    /// `others`: the checkouts that Overterm knows, this one among them or not.
    pub fn of(scan: &Scan, classes: &Classes, others: &[PathBuf], is_stale: bool) -> Self {
        let is_in = |path: &&PathBuf| path.starts_with(&scan.path) && **path != scan.path;
        let others: BTreeSet<PathBuf> = others.iter().filter(is_in).cloned().collect();
        let report = |others: &HashSet<PathBuf>| {
            let tracks = |folder: &Path| classes.tracks(folder);
            Report::of(scan, &Known { classes: &classes.by_path, tracks: &tracks, others })
        };
        let whole = report(&HashSet::new());
        let own = if others.is_empty() {
            whole.clone()
        } else {
            report(&others.iter().cloned().collect())
        };
        // The outermost: one inside another is counted with that one.
        let mut theirs = 0;
        let mut last: Option<&PathBuf> = None;
        for other in &others {
            if last.is_some_and(|last| other.starts_with(last)) {
                continue;
            }
            last = Some(other);
            theirs += scan.folder(other).map_or(0, |folder| folder.file_count);
        }
        let rows = own.rows.iter().filter(|row| row.size > 0);
        Self {
            size: own.size,
            frees: own.frees,
            is_partial: own.is_partial,
            by_class: rows.map(|row| (row.class, row.size)).collect(),
            files: scan.root.file_count.saturating_sub(theirs),
            changed: scan.root.newest.and_then(|at| Timestamp::from_second(at).ok()),
            is_stale,
            whole: Some(Whole { size: whole.size, frees: whole.frees, others }),
            kept: None,
        }
    }

    /// `5.2 GB · frees about 4.9 GB · 12,034 files`.
    pub fn said(&self) -> String {
        let mut said = text::at_least(self.size, self.is_partial);
        if let Some(frees) = text::frees(self.frees, self.size).filter(|_| !self.is_partial) {
            said.push_str(&format!(" · {frees}"));
        }
        format!("{said} · {}", text::count(self.files, "file", "files"))
    }

    pub fn of_class(&self, class: Class) -> u64 {
        self.by_class.get(&class).copied().unwrap_or(0)
    }

    /// What of its size stays when it goes.
    pub fn shared(&self) -> Option<u64> {
        self.frees.map(|frees| self.size.saturating_sub(frees))
    }

    /// What comes back by itself.
    pub fn regenerable(&self) -> u64 {
        [Class::Build, Class::Dependencies, Class::Cache]
            .into_iter()
            .map(|class| self.of_class(class))
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::tests::{folder, scan};

    fn figures(size: u64, frees: Option<u64>) -> Figures {
        Figures { size, frees, ..Figures::default() }
    }

    fn at(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    #[test]
    fn idle_is_no_tab_and_nothing_changed_for_thirty_days() {
        let now = at("2026-12-01T12:00:00Z");
        let changed = |at| Figures { changed: Some(at), ..figures(1, Some(1)) };
        let old = changed(at("2026-10-22T12:00:00Z"));
        let mut one = Checkout::default();
        assert!(one.is_idle(Some(&old), now));
        assert!(!one.is_idle(Some(&changed(now)), now));
        assert!(!one.is_idle(None, now), "one that wasn't read isn't said to be idle");
        one.tabs.push("a".to_owned());
        assert!(!one.is_idle(Some(&old), now));
    }

    #[test]
    fn a_checkout_in_one_line() {
        let mut one = Figures { files: 12_034, ..figures(5_200_000_000, Some(4_900_000_000)) };
        assert_eq!(one.said(), "5.2 GB · frees about 4.9 GB · 12,034 files");
        one.frees = Some(5_150_000_000);
        assert_eq!(one.said(), "5.2 GB · 12,034 files");
        (one.is_partial, one.frees, one.files) = (true, Some(1), 1);
        assert_eq!(one.said(), "≥ 5.2 GB · 1 file");
    }

    #[test]
    fn where_it_is_open_and_whose_it_is() {
        let mut one = Checkout { branch: Some("web".to_owned()), ..Checkout::default() };
        assert_eq!(one.place(), "no tab");
        one.tabs = vec!["api".to_owned(), "b".to_owned(), "c".to_owned()];
        one.merged = Some("its pull request was merged".to_owned());
        one.agent = made_by(Path::new("/w/app/.claude/worktrees/web")).map(str::to_owned);
        assert_eq!(one.place(), "“api” +2 · merged · agent: Claude");
        assert_eq!(made_by(Path::new("/w/worktrees/.claude")), None);
    }

    #[test]
    fn a_worktree_is_removed_by_its_window_only() {
        let mut one = Checkout {
            path: "/w/a".into(),
            repository: "/w/app".into(),
            branch: Some("a".to_owned()),
            ..Checkout::default()
        };
        let why = one.cant_be_removed().unwrap();
        assert_eq!(why, "No window shows “app”: remove it from a window of that repository");
        one.is_removable = true;
        assert_eq!(one.cant_be_removed(), None);
        one.tabs = vec!["a".to_owned()];
        assert_eq!(one.cant_be_removed().unwrap(), "Close its tab first: 1 open in “a”");
        one.is_main = true;
        assert!(one.cant_be_removed().unwrap().contains("main checkout"));
    }

    #[test]
    fn what_a_filter_reads_of_it() {
        let one = Checkout {
            path: "/w/a".into(),
            repository: "/w/app".into(),
            is_running: true,
            ..Checkout::default()
        };
        let now = at("2026-12-01T12:00:00Z");
        let mut read = figures(1_000, Some(950));
        read.by_class.insert(Class::Build, 10);
        let subject = one.subject(Some(&read), now);
        assert_eq!(subject.name, "a app");
        assert_eq!(subject.flags, [Flag::Running, Flag::Regenerable].into());
        read.frees = Some(949);
        assert!(one.subject(Some(&read), now).flags.contains(&Flag::Shared));
        assert_eq!(one.subject(None, now).size, None);
    }

    #[test]
    fn those_inside_it_are_counted_with_themselves() {
        let api = folder("api", 400, vec![folder("deep", 100, vec![])]);
        let root = folder("c", 500, vec![folder(".worktrees", 410, vec![api])]);
        let mut scan = scan("/c", root);
        scan.root.file_count = 90;
        scan.root.folders[0].folders[0].file_count = 60;
        scan.root.folders[0].folders[0].folders[0].file_count = 20;
        let known: Vec<PathBuf> =
            ["/c", "/c/.worktrees/api", "/c/.worktrees/api/deep", "/d"].map(PathBuf::from).into();
        let figures = Figures::of(&scan, &Classes::default(), &known, true);
        assert_eq!((figures.size, figures.frees, figures.files), (100, None, 30));
        assert!(figures.is_stale);
        let whole = figures.whole.unwrap();
        assert_eq!((whole.size, whole.frees, whole.others.len()), (500, Some(500), 2));
        let alone = Figures::of(&scan, &Classes::default(), &known[..1], false);
        assert_eq!((alone.size, alone.frees, alone.files), (500, Some(500), 90));
    }
}
