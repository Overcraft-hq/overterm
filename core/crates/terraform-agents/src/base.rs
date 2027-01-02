//! What a person hears of before a provider starts for an agent: a lock file that isn't
//! the base branch's, and providers that came with the repository ([`carried`]).
//! One yes to those is for the person's own plans too, as theirs is for an agent.
//!
//! The lock file says which providers may start, and an
//! agent may have written it and committed it, with the hash of a program of its own, or the
//! program itself. So a person hears of it before a provider starts by it, once for a root
//! and for what stands in it.
//!
//! The base branch is the remote's as this repository knows it, or a local one beside the
//! branch that is checked out. *An agent that moves that branch too* isn't noticed: what a
//! repository says of itself, whoever works in it can change.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use overterm_bridge::{Call, Question, ToolError};
use overterm_platform::process::Cancel;
use overterm_terraform::carried::{self, Carried};
use overterm_terraform::config::locked;
use overterm_terraform::risks::Risk;
use overterm_terraform::said::escaped;
use overterm_terraform_run::environment::settings;
use overterm_terraform_run::session::{LastLook, brings_another};

use crate::Agents;
use crate::places::{self, At, Here};
use crate::providers::text;

/// What a person hasn't heard of.
pub(crate) struct Foreign {
    lock: Option<Lock>,
    carried: Option<Carried>,
}

struct Lock {
    text: String,
    /// "Its lock file isn't main's: hashicorp/aws 5.80.0 → 6.2.0."
    said: String,
}

impl Foreign {
    /// For a question.
    pub(crate) fn said(&self) -> String {
        let lock = self.lock.as_ref().map(|lock| {
            let which = "The lock file says which providers may start";
            format!("{} {which}, and the agent may have written this one.", lock.said)
        });
        let carried = self.carried.as_ref();
        let carried = carried.map(|it| format!("{it} Your yes is for your own plans too."));
        lock.into_iter().chain(carried).collect::<Vec<_>>().join("\n\n")
    }
}

/// How long a call waits for the end of an init.
const INIT: Duration = Duration::from_secs(240);

/// What a person has agreed to: this lock file, for a root at this path.
pub(crate) type Known = (String, String);

impl Agents {
    /// Whether there is something that a person should hear of before a provider starts.
    /// What `reaches` real things has the person's variables, and so their settings.
    pub(crate) fn foreign(
        &self,
        call: &Call,
        here: &Here,
        at: &At,
        reaches: bool,
    ) -> Option<Foreign> {
        let settings = if reaches { settings(&self.environment) } else { Vec::new() };
        let settings = settings.iter().map(PathBuf::as_path);
        let git = |folder: &Path, asked: &[&str]| self.git_in(call, folder, asked);
        let carried = carried::carried(&at.folder, false, settings, git);
        let carried = carried.filter(|it| !self.session.agreed().has(it));
        let lock = self.foreign_lock(call, here, at);
        (lock.is_some() || carried.is_some()).then_some(Foreign { lock, carried })
    }

    /// For a plan, once it is its turn: whether its root is still none of production, on the
    /// same state and with no more `risks` than these, its lock file the one that is here now,
    /// and all that the repository brings agreed to. What a person is asked about is read after
    /// this, so nothing that comes meanwhile is missed.
    pub(crate) fn last_look(&self, here: &Here, at: &At, risks: BTreeSet<Risk>) -> LastLook {
        let (host, profile, backend) = (self.host.clone(), self.profile.clone(), at.root.backend());
        let (own, root) = (here.clone(), at.path.clone());
        let (git, agreed) = (self.git.clone(), self.session.agreed().clone());
        let (settings, folder) = (settings(&self.environment), at.folder.clone());
        let (checkout, path) = (here.checkout.clone(), at.lock());
        let lock = text(&checkout, &path);
        Box::new(move || {
            let git = |folder: &Path, asked: &[&str]| {
                let said = git.as_ref()?.run(folder, asked, &Cancel::new()).ok()?;
                (!said.cut).then_some(said.text)
            };
            let now = places::at(&*host, profile.as_deref(), &own, &root);
            if let Some(why) = now.as_ref().and_then(At::production) {
                return Err(format!("{why}: nothing was run"));
            }
            let is_same = now.is_some_and(|now| now.root.backend() == backend)
                && own.checkout.risks(&folder).is_some_and(|it| it.is_subset(&risks));
            let settings = settings.iter().map(PathBuf::as_path);
            let brought = carried::carried(&folder, false, settings, git);
            let is_agreed = brought.as_ref().is_none_or(|it| agreed.has(it));
            match is_same && is_agreed && text(&checkout, &path) == lock {
                true => Ok(brought),
                false => Err(brings_another("plan again")),
            }
        })
    }

    /// Not the base branch's, as it is now or was where this branch began, nor one they
    /// have agreed to.
    fn foreign_lock(&self, call: &Call, here: &Here, at: &At) -> Option<Lock> {
        let text = here.text(&at.lock())?;
        if self.known().contains(&(at.path.clone(), text.clone())) {
            return None;
        }
        let of = |commit: &str| {
            let asked = format!("{commit}:./{}", at.lock());
            self.git(call, &here.checkout, &["cat-file", "blob", &asked]).map(plain)
        };
        let Some(base) = self.base(call, here) else {
            let said = format!(
                "There is no other branch to compare its lock file with. It names {}.",
                all(&text)
            );
            return Some(Lock { text, said });
        };
        let theirs = of(&base);
        if theirs.as_ref() == Some(&text) {
            return None;
        }
        let began = self.git(call, &here.checkout, &["merge-base", "HEAD", &base]);
        if began.and_then(|began| of(began.trim())).as_ref() == Some(&text) {
            return None;
        }
        let name = ["refs/remotes/", "refs/heads/"].iter().find_map(|it| base.strip_prefix(it));
        let name = escaped(name.unwrap_or(&base)).into_owned();
        let said = match theirs {
            None => format!("{name} has no lock file for it. This one names {}.", all(&text)),
            Some(theirs) => {
                format!("Its lock file isn't {name}'s: {}.", difference(&theirs, &text))
            }
        };
        Some(Lock { text, said })
    }

    /// A person has said yes to it.
    pub(crate) fn agree(&self, at: &At, foreign: Foreign) {
        if let Some(lock) = foreign.lock {
            self.known().insert((at.path.clone(), lock.text));
        }
        if let Some(carried) = &foreign.carried {
            self.session.agreed().add(carried);
        }
    }

    /// The root once no init of it is on its way any more: what is there before is half of
    /// what it needs. After [`INIT`] it is as it stands.
    pub(crate) fn after_init(&self, call: &Call, here: &Here, at: At) -> Result<At, ToolError> {
        const LOOK: Duration = Duration::from_millis(200);
        let until = Instant::now() + INIT;
        let mut has_waited = false;
        while let Some(init) = self.session.last_init(&here.place(&at)).filter(|it| !it.is_over()) {
            if Instant::now() > until || call.cancel().is_cancelled() {
                return Ok(at);
            }
            has_waited = true;
            init.wait(LOOK);
        }
        if !has_waited {
            return Ok(at);
        }
        let gone = || ToolError::refused(format!("{} can't be read.", at.name()));
        self.at(here, &at.path).ok_or_else(gone)
    }

    /// An error where one is on its way: nothing may start there before it is over.
    pub(crate) fn is_no_init_going(&self, here: &Here, at: &At) -> Result<(), ToolError> {
        match self.session.last_init(&here.place(at)).filter(|it| !it.is_over()) {
            None => Ok(()),
            Some(_) => Err(ToolError::refused(format!(
                "An init of {} is on its way in Overterm, and nothing was run: call again once it \
                 is done.",
                at.name()
            ))),
        }
    }

    /// Whether the providers of a root may start for an agent, a person asked where the
    /// lock file is another or the repository brings them. `Some` says why they may not.
    pub(crate) fn may_start(
        &self,
        call: &Call,
        here: &Here,
        at: &At,
    ) -> Result<Option<String>, ToolError> {
        self.is_no_init_going(here, at)?;
        /// An agent may write another while the person reads.
        const QUESTIONS: usize = 3;
        for _ in 0..QUESTIONS {
            if let Some(why) = self.withheld(call, here, at) {
                return Ok(Some(why));
            }
            let Some(foreign) = self.foreign(call, here, at, false) else { return Ok(None) };
            let detail = format!(
                "A provider is a program. It would run on this computer outside whatever keeps \
                 the agent in, without your credentials.\n\n{}",
                foreign.said()
            );
            let title = format!("Start the providers of {} for the agent?", at.name());
            let mut question = Question::new(title, detail, "Start Them");
            question.scope = Some(at.title());
            call.ask(question)?;
            self.agree(at, foreign);
        }
        Ok(Some("what starts there changes faster than a person can agree to it".to_owned()))
    }

    /// The branch that this one is compared with, by its whole name.
    pub(crate) fn base(&self, call: &Call, here: &Here) -> Option<String> {
        let asked = [
            "for-each-ref",
            "--format=%(refname) %(symref)",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/main",
            "refs/remotes/origin/master",
            "refs/heads/main",
            "refs/heads/master",
        ];
        let listed = self.git(call, &here.checkout, &asked)?;
        // Nothing where no branch is checked out.
        let current = self.git(call, &here.checkout, &["symbolic-ref", "-q", "HEAD"]);
        chosen(&listed, current.as_deref().map(str::trim))
    }
}

/// The remote's default branch, then the usual names there, then here. The branch that is
/// checked out says nothing of itself.
fn chosen(listed: &str, current: Option<&str>) -> Option<String> {
    let there: BTreeMap<&str, &str> =
        listed.lines().map(|line| line.split_once(' ').unwrap_or((line, ""))).collect();
    let default = there.get("refs/remotes/origin/HEAD").filter(|it| !it.is_empty()).copied();
    let usual = [
        "refs/remotes/origin/main",
        "refs/remotes/origin/master",
        "refs/heads/main",
        "refs/heads/master",
    ];
    let usual = usual.into_iter().filter(|name| there.contains_key(name));
    let mut all = default.into_iter().chain(usual);
    all.find(|name| Some(*name) != current).map(str::to_owned)
}

/// Where git writes a file with Windows' ends of lines it is the same one.
pub(crate) fn plain(text: String) -> String {
    text.replace("\r\n", "\n")
}

fn listed(mut names: Vec<String>, nothing: &str) -> String {
    /// So many providers are named.
    const NAMED: usize = 10;
    if names.is_empty() {
        return nothing.to_owned();
    }
    let more = names.len().saturating_sub(NAMED);
    names.truncate(NAMED);
    if more > 0 {
        names.push(format!("and {more} more"));
    }
    names.join(", ")
}

fn versions(text: &str) -> BTreeMap<String, String> {
    let versions = locked(text).into_iter().map(|one| {
        let provider = &one.provider;
        let name = match provider.host.as_deref() {
            Some("registry.terraform.io") => format!("{}/{}", provider.namespace, provider.kind),
            _ => provider.to_string(),
        };
        let version = one.version.as_deref().unwrap_or("without a version");
        (escaped(&name).into_owned(), escaped(version).into_owned())
    });
    versions.collect()
}

fn all(text: &str) -> String {
    let named = versions(text).into_iter().map(|(name, version)| format!("{name} {version}"));
    listed(named.collect(), "no provider")
}

/// What a person sees of it: another version, a new provider, or the same with other
/// hashes, by which another program would be started.
fn difference(theirs: &str, ours: &str) -> String {
    let (before, now) = (versions(theirs), versions(ours));
    let mut changes = Vec::new();
    for (name, version) in &now {
        match before.get(name) {
            None => changes.push(format!("{name} {version} is new")),
            Some(before) if before != version => {
                changes.push(format!("{name} {before} → {version}"));
            }
            Some(_) => {}
        }
    }
    let gone = before.keys().filter(|name| !now.contains_key(*name));
    changes.extend(gone.map(|name| format!("{name} is gone")));
    listed(changes, "the same versions with other hashes, by which other programs may start")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_base_is_the_remotes_and_never_the_branch_itself() {
        const REMOTE: &str = "refs/remotes/origin/";
        let head = format!("{REMOTE}HEAD {REMOTE}develop\n");
        let main = format!("{REMOTE}main \nrefs/heads/main \n");
        let own = Some("refs/heads/main");
        assert_eq!(chosen(&format!("{head}{main}"), own).unwrap(), format!("{REMOTE}develop"));
        assert_eq!(chosen(&main, own).unwrap(), format!("{REMOTE}main"));
        let local = "refs/heads/main \n";
        assert_eq!(chosen(local, Some("refs/heads/work")).unwrap(), "refs/heads/main");
        assert_eq!(chosen(local, None).unwrap(), "refs/heads/main");
        assert_eq!(chosen(local, own), None);
        assert_eq!(chosen("", None), None);
    }

    #[test]
    fn what_differs_is_said_by_name() {
        let provider = |name: &str, version: &str, hash: &str| {
            format!(
                "provider \"registry.terraform.io/{name}\" {{\n  version = \"{version}\"\n  \
                 hashes = [\n    \"h1:{hash}\",\n  ]\n}}\n"
            )
        };
        let aws = provider("hashicorp/aws", "5.80.0", "a");
        let theirs = format!("{aws}{}", provider("hashicorp/tls", "4.0.0", "a"));
        let ours = [provider("hashicorp/aws", "6.2.0", "b"), provider("acme/net", "1.0.0", "c")];
        assert_eq!(
            difference(&theirs, &ours.concat()),
            "acme/net 1.0.0 is new, hashicorp/aws 5.80.0 → 6.2.0, hashicorp/tls is gone"
        );
        let other = difference(&aws, &provider("hashicorp/aws", "5.80.0", "b"));
        assert!(other.starts_with("the same versions with other hashes"), "{other}");
        assert_eq!((&*all(&aws), &*all("")), ("hashicorp/aws 5.80.0", "no provider"));
    }
}
