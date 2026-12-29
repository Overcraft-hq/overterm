//! Whether what is checked out has got to the cluster: what an object that takes its
//! manifests from the checkout's repository has applied, held against the checkout.
//!
//! - What it **applied** counts. What Flux tried and failed at, and what was only fetched,
//!   are said beside it and never as deployed.
//! - A change under the object's own paths is one more thing that is counted: its path,
//!   those that make Argo CD look at a commit, and what its kustomization names there.
//! - The checkout's git answers, by [`git`]'s commands alone. Nothing is fetched, so all of
//!   it is as of the last time somebody did.
//!
//! [`Asks`] and [`Stands`] are all that git is asked about: an answer holds until one of
//! them is another. How the object is, and what its failure says, is of the [`Question`],
//! and is said with the same answer.
//!
//! [`answer`] blocks: it is for a thread of its own.

use std::fs::{self, File};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::Read;
use std::path::Path;

use overterm_masking::scrub;

use crate::brief::Part;
use crate::checkout::{Checkout, Why, source_of, tracked};
use crate::git::{self, Commit, Found, Ref};
use crate::ladder::{Peers, untried};
use crate::manifests;
use crate::object::{Object, Role, Tool};
use crate::path::{Inside, Place};
use crate::revision::Revision;

/// The most changed files that are kept.
pub const FILES: usize = 200;
/// So many commits an agent is told of.
const COMMITS: usize = 20;
/// A kustomization is read only up to this.
const LONGEST: u64 = 256 << 10;

/// Runs git with these words in the checkout: what it printed, or what it said was wrong.
///
/// In English (`LC_ALL=C`), and where it may fetch nothing: a checkout that has only some of
/// its objects would ask for the rest.
pub type Run<'a> = dyn Fn(Vec<String>) -> Result<String, String> + 'a;

/// What the checkout is at.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stands {
    pub head: Option<Commit>,
    pub branch: Option<String>,
    /// Another number wherever a branch or a tag moved.
    refs: u64,
}

/// What an object has applied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Applied {
    /// How a commit is called, in full or by how it begins.
    Commit(Commit),
    /// What names none: `chart 1.4.2`.
    Other(String),
    Nothing,
}

/// A revision that is there and isn't applied.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Fetched {
    shown: String,
    commit: Option<Commit>,
    /// What is applied in its place.
    applied: Option<String>,
}

/// What Flux tried and couldn't do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Attempt {
    shown: String,
    pub(crate) commit: Option<Commit>,
    pub(crate) why: Option<String>,
    /// `a77b0d1 is still applied`.
    pub(crate) after: String,
}

/// What git is asked about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asks {
    tool: Tool,
    applied: Applied,
    fetched: Option<Fetched>,
    /// Where the object's manifests are in the checkout.
    path: Option<Inside>,
    /// Those that make Argo CD look at a commit, as they are written.
    generate_paths: Vec<String>,
    /// Its branch or tag, and the remote that has it.
    follows: Option<String>,
    remote: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub asks: Asks,
    /// `Kustomization acme-apps, Ready`.
    said: String,
    attempt: Option<Attempt>,
    /// Which of its sources has the checkout, where the object itself says which commit of
    /// it it has applied.
    pub(crate) at: Option<usize>,
}

/// What the checkout says to it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    /// `manifests at a77b0d1, up to date with origin/main; this branch is 1 commit ahead`.
    pub manifests: String,
    /// What is applied, where the checkout has something that isn't in it or the other way
    /// round.
    pub differs_from: Option<Commit>,
    /// Whether what is checked out isn't all in what is applied, as far as git knows.
    pub is_ahead: bool,
    pub fetched: Option<String>,
    /// `no change under apps/web since a77b0d1 on origin/main`.
    pub since: Option<String>,
    pub changed: Option<Changed>,
    /// What couldn't be compared, and what wasn't followed.
    pub besides: Vec<String>,
    /// Whether anything of it is only as new as the checkout's last fetch.
    pub is_of_last_fetch: bool,
    /// The commit that is applied, and the one that is followed or was fetched since.
    applied: Option<Commit>,
    newer: Option<Commit>,
}

/// The files that this branch changes under the object's paths.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Changed {
    /// The first [`FILES`].
    pub files: Vec<String>,
    pub more: usize,
    /// `apps/web, base/web.yaml`.
    pub under: String,
    /// `origin/main`.
    pub against: String,
    /// Where the two parted, and what is checked out.
    pub base: Commit,
    pub head: Commit,
}

impl Stands {
    /// `None` where git can't say.
    pub fn read(run: &Run) -> Option<Self> {
        let refs = run(git::refs()).ok()?;
        let mut hasher = DefaultHasher::new();
        refs.hash(&mut hasher);
        let branch = run(git::branch()).ok().map(|it| it.trim().to_owned());
        Some(Self {
            head: one(run(git::head())),
            branch: branch.filter(|it| !it.is_empty()),
            refs: hasher.finish(),
        })
    }
}

/// The commit that git found.
pub(crate) fn one(answer: Result<String, String>) -> Option<Commit> {
    match found(answer) {
        Found::One(commit) => Some(commit),
        _ => None,
    }
}

pub(crate) fn found(answer: Result<String, String>) -> Found {
    match answer {
        Ok(output) => Found::of(true, &output, ""),
        Err(errors) => Found::of(false, "", &errors),
    }
}

/// The commit a revision names, in full or by how it begins.
pub(crate) fn commit_of(text: &str) -> Option<Commit> {
    let commit = Revision::of(text).commit;
    if let Some(commit) = commit {
        return Commit::of(&commit);
    }
    // As Argo CD writes one short. A number may be a build's.
    let is_number = text.bytes().all(|it| it.is_ascii_digit());
    Commit::of(text).filter(|_| !is_number)
}

/// `c03f9aa` where it names a commit, else as it is shown.
pub(crate) fn said(text: &str) -> String {
    let revision = Revision::of(text);
    let commit = revision.commit.filter(|_| !revision.is_prefix).and_then(|it| Commit::of(&it));
    commit.map_or(revision.shown, |it| it.short().to_owned())
}

fn some(text: Option<&String>) -> Option<&String> {
    text.filter(|it| !it.trim().is_empty())
}

/// One source's of several, or the only one.
pub(crate) fn of_source(revisions: &[String], at: usize) -> Option<&String> {
    some(revisions.get(at).or(if let [one] = revisions { Some(one) } else { None }))
}

impl Question {
    /// `from`: why `object` is said to deploy the checkout. `None` where that isn't because
    /// its manifests come from there. `word`: how the object is.
    pub fn of(
        object: &Object,
        from: &Why,
        checkout: &Checkout,
        objects: &Peers,
        word: Option<&str>,
    ) -> Option<Self> {
        if !from.is_from_repository() {
            return None;
        }
        let at = from.source().unwrap_or(0);
        let follows = tracked(object, from.source(), checkout, objects);
        let (name, remote) = follows.filter(|it| it.is_gits).map_or((None, None), |it| {
            // One that is held at a commit follows nothing.
            (it.name.filter(|name| Revision::of(name).commit.is_none()), it.remote)
        });
        let word = word.map(|it| format!(", {it}")).unwrap_or_default();
        let has = applied(object, at, objects);
        let is_told = !matches!(has, Applied::Other(_));
        let is_told = is_told && has == applied(object, at, &Peers::of([object]));
        Some(Self {
            asks: Asks {
                tool: object.key.role.tool(),
                applied: has,
                fetched: fetched(object, at, objects),
                path: match from {
                    Why::Here { at, .. } => Some(at.clone()),
                    _ => None,
                },
                generate_paths: object
                    .application()
                    .map(|it| it.manifest_paths.clone())
                    .unwrap_or_default(),
                follows: name,
                remote,
            },
            said: format!("{} {}{word}", object.key.role.kind(), object.key.name),
            attempt: attempt(object),
            at: is_told.then_some(at),
        })
    }

    /// `from Flux's applied revision (Kustomization acme-apps, Ready)`.
    pub fn source(&self) -> String {
        format!("from {} ({})", self.asks.revision(), self.said)
    }

    /// `Flux tried c03f9aa (this branch's HEAD) and failed: …; a77b0d1 is still applied`.
    pub fn attempted(&self, stands: &Stands) -> Option<String> {
        let attempt = self.attempt.as_ref()?;
        let is_head = attempt.commit.is_some() && attempt.commit == stands.head;
        let head = if is_head { " (this branch's HEAD)" } else { "" };
        let why = attempt.why.iter().map(|it| format!(": {it}")).collect::<String>();
        Some(format!("Flux tried {}{head} and failed{why}; {}", attempt.shown, attempt.after))
    }
}

impl Question {
    /// What an agent is told of the checkout beside why the object isn't well: how far it
    /// got, the commits that didn't get there and what this branch changes. `name` is the
    /// checkout's.
    pub fn told(&self, answer: &Answer, stands: &Stands, name: &str, run: &Run) -> Vec<Part> {
        let mut lines = vec![format!("Checkout {name}: {} ({}).", answer.manifests, self.source())];
        let changed = answer.changed.as_ref();
        let against = changed.map(|it| format!("{it} (against {})", it.against));
        let more = self.attempted(stands).into_iter().chain(answer.fetched.clone());
        let more = more.chain(answer.since.clone()).chain(against);
        lines.extend(more.chain(answer.besides.iter().cloned()).map(|it| format!("{it}.")));
        lines.push("What git says is as of the checkout's last fetch.".into());
        let mut parts = vec![Part { title: "checkout", text: scrub(&lines.join("\n")).into() }];

        let tried = self.attempt.as_ref().and_then(|it| it.commit.clone());
        let ends = answer.applied.as_ref().zip(tried.as_ref().or(answer.newer.as_ref()));
        if let Some((from, to)) = ends.filter(|(from, to)| from != to)
            && let Ok(commits) = run(git::log(from, to, COMMITS))
            && !commits.trim().is_empty()
        {
            let (from, to) = (from.short(), to.short());
            let head = format!(
                "From {from}, which is applied, to {to}, the newest first and {COMMITS} at most:"
            );
            let text = scrub(&format!("{head}\n{}", commits.trim_end())).into();
            parts.push(Part { title: "commits", text });
        }
        if let Some(changed) = changed.filter(|it| !it.files.is_empty()) {
            let more = (changed.more > 0).then(|| format!("\nand {} more", changed.more));
            let text = format!(
                "What this branch changes under {}, against {}:\n{}{}",
                changed.under,
                changed.against,
                changed.files.join("\n"),
                more.unwrap_or_default()
            );
            parts.push(Part { title: "changed files", text: scrub(&text).into() });
        }
        parts
    }
}

pub(crate) fn applied(object: &Object, at: usize, objects: &Peers) -> Applied {
    let revisions = &object.revisions;
    let (text, is_chart) = match object.key.role {
        Role::Application => {
            let is_chart = object.sources.get(at).is_some_and(|it| it.chart.is_some());
            (of_source(&revisions.applied, at), is_chart)
        }
        Role::Kustomization => {
            let text = some(revisions.applied.first());
            // An artifact's own revision is a digest; what it was built from is a commit.
            let artifact = source_of(object, objects)
                .filter(|(source, _)| source.key.role == Role::OciRepository)
                .and_then(|(source, _)| source.flux()?.artifact.as_ref())
                .filter(|it| it.revision.as_ref() == text);
            let built = artifact.and_then(|it| it.made_from.as_ref()?.1.as_deref());
            if let Some(commit) = built.and_then(commit_of) {
                return Applied::Commit(commit);
            }
            (text, false)
        }
        Role::HelmRelease => {
            let release = revisions.release.as_ref();
            (some(release.and_then(|it| it.chart_version.as_ref())), true)
        }
        _ => (None, false),
    };
    let Some(text) = text else { return Applied::Nothing };
    let revision = Revision::of(text);
    // A chart's version is none, however it looks: only what it was built from.
    if let Some(commit) = commit_of(text).filter(|_| !is_chart || revision.is_prefix) {
        return Applied::Commit(commit);
    }
    Applied::Other(match revision.digest {
        Some(_) if !is_chart => revision.shown,
        _ => format!("chart {}", revision.shown),
    })
}

fn fetched(object: &Object, at: usize, objects: &Peers) -> Option<Fetched> {
    let revisions = &object.revisions;
    let (new, applied) = match object.key.role {
        Role::Application => {
            let applied = of_source(&revisions.applied, at)?;
            (of_source(&revisions.wanted, at)?.clone(), Some(applied))
        }
        Role::Kustomization => (untried(object, objects)?.0, some(revisions.applied.first())),
        _ => {
            // A chart's version there and its source's revision aren't of one kind.
            let release = revisions.release.as_ref();
            let applied = release.and_then(|it| it.chart_version.as_ref());
            (untried(object, objects)?.0, some(applied))
        }
    };
    (Some(&new) != applied).then(|| Fetched {
        shown: Revision::of(&new).shown,
        commit: commit_of(&new),
        applied: applied.map(|it| Revision::of(it).shown),
    })
}

/// What Flux tried, where that failed and something else is applied.
pub(crate) fn attempt(object: &Object) -> Option<Attempt> {
    let ready = object.condition("Ready").filter(|it| it.status == "False")?;
    let revisions = &object.revisions;
    let tried = some(revisions.attempted.as_ref())?;
    let after = match object.key.role {
        Role::Kustomization => {
            let applied = some(revisions.applied.first()).filter(|it| *it != tried)?;
            format!("{} is still applied", said(applied))
        }
        Role::HelmRelease => {
            let release = revisions.release.as_ref()?;
            let version = some(release.chart_version.as_ref())?;
            let status = release.status.as_deref().unwrap_or("deployed");
            if version == tried && status == "deployed" {
                return None;
            }
            let version = Revision::of(version).shown;
            match ready.reason.as_deref() {
                Some("RollbackSucceeded") => format!("rolled back to {version}"),
                _ => format!("{version} is {status}"),
            }
        }
        _ => return None,
    };
    Some(Attempt {
        shown: said(tried),
        commit: commit_of(tried),
        why: object.last_error.clone().or_else(|| ready.reason.clone()),
        after,
    })
}

impl Asks {
    /// `Argo CD's synced revision`.
    fn revision(&self) -> String {
        let done = if self.tool == Tool::ArgoCd { "synced" } else { "applied" };
        format!("{}'s {done} revision", self.tool)
    }
}

fn commits(count: usize) -> String {
    format!("{count} commit{}", if count == 1 { "" } else { "s" })
}

fn count(answer: Result<String, String>) -> Option<usize> {
    answer.ok()?.trim().parse().ok()
}

/// A branch or a tag as a person reads it, and what it is at.
pub(crate) struct Followed {
    pub name: String,
    pub at: Commit,
}

/// Where the checkout has what is followed: as the remote has it, or as its own.
fn followed(asks: &Asks, run: &Run) -> Result<Followed, Option<String>> {
    let name = asks.follows.as_deref().ok_or(None)?;
    let (branch, tag) = match name.strip_prefix("refs/tags/") {
        Some(tag) => (None, Some(tag)),
        None => {
            let whole = name.strip_prefix("refs/heads/");
            (Some(whole.unwrap_or(name)), whole.is_none().then_some(name))
        }
    };
    let mut places = Vec::new();
    if let Some(branch) = branch {
        let of_remote = asks.remote.as_deref().and_then(|remote| {
            Some((Ref::of_remote(remote, branch)?, format!("{remote}/{branch}")))
        });
        places.extend(of_remote);
        places.extend(Ref::of(&format!("refs/heads/{branch}")).map(|it| (it, branch.into())));
    }
    if let Some(tag) = tag {
        places.extend(Ref::of(&format!("refs/tags/{tag}")).map(|it| (it, format!("tag {tag}"))));
    }
    // A range of versions, say.
    let first = places.first().map(|it| it.1.clone()).ok_or(None)?;
    let found = places
        .into_iter()
        .find_map(|(place, name)| one(run(place.verify())).map(|at| Followed { name, at }));
    found.ok_or_else(|| Some(format!("{first} isn't in this checkout — fetch to compare")))
}

/// What the checkout at `root` says to `asks`.
pub fn answer(asks: &Asks, stands: &Stands, root: &Path, run: &Run) -> Answer {
    let mut answer = Answer {
        manifests: String::new(),
        differs_from: None,
        is_ahead: true,
        fetched: None,
        since: None,
        changed: None,
        besides: Vec::new(),
        is_of_last_fetch: false,
        applied: None,
        newer: None,
    };
    let followed = match followed(asks, run) {
        Ok(followed) => Some(followed),
        Err(why) => {
            answer.besides.extend(why);
            None
        }
    };

    let mut applied = None;
    answer.manifests = match &asks.applied {
        Applied::Nothing if asks.tool == Tool::ArgoCd => {
            "Argo CD hasn't synced a revision yet".into()
        }
        Applied::Nothing => "Flux hasn't applied a revision yet".into(),
        Applied::Other(shown) => format!("{} isn't a commit ({shown})", asks.revision()),
        Applied::Commit(named) => match found(run(named.verify())) {
            Found::One(commit) => {
                let it = held("manifests at", &commit, followed.as_ref(), stands, run);
                answer.differs_from = it.differs.then(|| commit.clone());
                answer.is_ahead = it.is_ahead;
                applied = Some(commit);
                it.words
            }
            Found::Several => {
                format!("manifests at {named}, which names several commits here (ambiguous)")
            }
            Found::None => {
                format!("manifests at {}, not in this checkout — fetch to compare", named.short())
            }
        },
    };

    let mut fetches = None;
    if let Some(fetched) = &asks.fetched {
        let new = fetched.commit.as_ref().and_then(|it| one(run(it.verify())));
        answer.fetched = Some(newer(asks.tool, fetched, applied.as_ref(), new.as_ref(), run));
        fetches = new;
    }

    answer.is_of_last_fetch = applied.is_some();
    answer.applied.clone_from(&applied);
    answer.newer = fetches.or_else(|| followed.as_ref().map(|it| it.at.clone()));
    let Some(path) = &asks.path else { return answer };
    let (paths, besides) = paths(path, &asks.generate_paths, root);
    answer.besides.extend(besides);
    let Some(followed) = followed else { return answer };
    answer.is_of_last_fetch = true;
    let under = under(&paths);
    if asks.tool == Tool::ArgoCd
        && let Some(applied) = &applied
        && let Some(words) = git::count(applied, &followed.at, &paths)
        && let Some(count) = count(run(words))
    {
        let (since, on) = (applied.short(), &followed.name);
        answer.since = Some(match count {
            0 => format!("no change under {under} since {since} on {on}"),
            _ => format!("{} under {under} on {on} since {since}, not synced", commits(count)),
        });
    }
    if let Some(head) = &stands.head
        && let Some(base) = one(run(git::merge_base(&followed.at)))
        && let Some(words) = git::changed(&base, &paths)
        && let Ok(output) = run(words)
    {
        let mut files: Vec<String> = git::files(&output).map(Into::into).collect();
        let more = files.len().saturating_sub(FILES);
        files.truncate(FILES);
        let (against, head) = (followed.name, head.clone());
        answer.changed = Some(Changed { files, more, under, against, base, head });
    }
    answer
}

pub(crate) struct Held {
    pub words: String,
    pub differs: bool,
    /// Whether what is checked out has something that isn't in it.
    pub is_ahead: bool,
}

/// Where what is applied stands beside what is followed and what is checked out, and whether
/// it and that differ.
pub(crate) fn held(
    what: &str,
    applied: &Commit,
    to: Option<&Followed>,
    at: &Stands,
    run: &Run,
) -> Held {
    let mut words = format!("{what} {}", applied.short());
    if let Some(to) = to
        && let Some(behind) = count(run(git::behind(applied, &to.at)))
    {
        words += &match behind {
            0 => format!(", up to date with {}", to.name),
            _ => format!(", {} behind {}", commits(behind), to.name),
        };
    }
    let here = if at.branch.is_some() { "this branch" } else { "HEAD" };
    let Some(head) = &at.head else {
        return Held { words, differs: false, is_ahead: false };
    };
    if head == applied {
        words += &format!("; {here} is at it");
        return Held { words, differs: false, is_ahead: false };
    }
    let sides = run(git::apart(applied, head)).ok();
    let Some((elsewhere, ahead)) = sides.as_deref().and_then(git::sides) else {
        return Held { words, differs: true, is_ahead: true };
    };
    words += &match ahead {
        0 => format!("; nothing on {here} is newer"),
        _ => format!("; {here} is {} ahead", commits(ahead)),
    };
    if elsewhere > 0 {
        words += &format!("; it has {} {here} doesn't", commits(elsewhere));
    }
    Held { words, differs: true, is_ahead: ahead > 0 }
}

/// What is there and isn't applied, and which of the two is newer where git has both.
fn newer(
    tool: Tool,
    fetched: &Fetched,
    applied: Option<&Commit>,
    new: Option<&Commit>,
    run: &Run,
) -> String {
    let words = match (tool, &fetched.applied) {
        (Tool::ArgoCd, applied) => {
            let applied = applied.as_deref().unwrap_or("something else");
            format!("git has {}; Argo CD synced {applied}", fetched.shown)
        }
        (Tool::Flux, _) => format!("Flux fetched {}, not applied yet", fetched.shown),
    };
    let Some(((applied, new), shown)) = applied.zip(new).zip(fetched.applied.as_ref()) else {
        return words;
    };
    let is_made_from = |new, old| run(git::is_ancestor(old, new)).is_ok();
    let order = match () {
        () if applied == new => return words,
        () if is_made_from(new, applied) => format!("newer than {shown}"),
        () if is_made_from(applied, new) => format!("older than {shown}"),
        () => format!("not on {shown}'s line"),
    };
    format!("{words} ({order})")
}

/// `apps/web, base/web.yaml`; of many only the first.
fn under(paths: &[Inside]) -> String {
    match paths {
        [first, .., _, _, _] => format!("{first} and {} more paths", paths.len() - 1),
        _ => paths.iter().map(ToString::to_string).collect::<Vec<_>>().join(", "),
    }
}

/// Everything that the manifests at `path` are made of: it, the paths that make Argo CD look
/// at a commit, and what its kustomization names, that one alone and not those it leads to.
/// And what of them isn't counted.
fn paths(path: &Inside, generate_paths: &[String], root: &Path) -> (Vec<Inside>, Vec<String>) {
    let mut all = vec![path.clone()];
    let (mut elsewhere, mut left_out) = (0, 0);
    let mut besides = Vec::new();
    let mut take = |place| match place {
        Place::There(inside) => all.push(inside),
        _ => left_out += 1,
    };
    for own in generate_paths.iter().map(|it| it.trim()).filter(|it| !it.is_empty()) {
        take(Place::of_generate_path(own, path.path(), root));
    }
    match kustomization(path, root) {
        Kustomization::Names(names) => {
            for name in names.iter().map(|it| it.trim()).filter(|it| !it.is_empty()) {
                if is_elsewhere(name) {
                    elsewhere += 1;
                } else {
                    take(match name.starts_with('/') {
                        true => Place::of(name, root),
                        false => Place::of(&format!("{}/{name}", dotted(path)), root),
                    });
                }
            }
        }
        Kustomization::TooLong => {
            besides.push("its kustomization.yaml is over 256 KB, not read".into());
        }
        Kustomization::None => {}
    }
    if elsewhere > 0 {
        let entries = if elsewhere == 1 { "entry" } else { "entries" };
        besides
            .push(format!("{elsewhere} remote {entries} of its kustomization.yaml not followed"));
    }
    if left_out > 0 {
        let paths = if left_out == 1 { "path" } else { "paths" };
        besides.push(format!("{left_out} {paths} outside the checkout or not here left out"));
    }
    // One in another adds nothing.
    let mut kept: Vec<Inside> = Vec::new();
    for inside in &all {
        let is_within = |other: &Inside| other != inside && inside.is_in(other);
        if !all.iter().any(is_within) && !kept.contains(inside) {
            kept.push(inside.clone());
        }
    }
    (kept, besides)
}

/// From the top: an empty path before a `/` would be the disk's.
fn dotted(path: &Inside) -> &str {
    if path.path().is_empty() { "." } else { path.path() }
}

enum Kustomization {
    Names(Vec<String>),
    TooLong,
    None,
}

fn kustomization(path: &Inside, root: &Path) -> Kustomization {
    for name in ["kustomization.yaml", "kustomization.yml", "Kustomization"] {
        let Place::There(file) = Place::of(&format!("{}/{name}", dotted(path)), root) else {
            continue;
        };
        let file = root.join(file.path());
        // Nothing but a file: a pipe would never end.
        let Some(facts) = fs::symlink_metadata(&file).ok().filter(|it| it.is_file()) else {
            continue;
        };
        if facts.len() > LONGEST {
            return Kustomization::TooLong;
        }
        let mut text = String::new();
        let read = File::open(&file).and_then(|it| it.take(LONGEST).read_to_string(&mut text));
        let names = read.ok().and_then(|_| manifests::named_by_kustomization(&text));
        return names.map_or(Kustomization::None, Kustomization::Names);
    }
    Kustomization::None
}

/// Whether kustomize would fetch it.
fn is_elsewhere(name: &str) -> bool {
    name.contains("://")
        || name.contains("?ref=")
        || ["git@", "github.com/", "gitlab.com/"].iter().any(|it| name.starts_with(it))
}

/// `3 files under apps/web on this branch`.
impl std::fmt::Display for Changed {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let count = self.files.len() + self.more;
        match count {
            0 => f.write_str("no change")?,
            1 => f.write_str("1 file")?,
            _ => write!(f, "{count} files")?,
        }
        write!(f, " under {} on this branch", self.under)
    }
}
