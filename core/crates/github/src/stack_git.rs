//! What the stacks are read from, and a restack done (Swift's `StackTrunk`,
//! `StackReader`, `Restack`): every call through the person's git, run by
//! `overterm-git`. gh is never asked here: the pull requests are the list
//! the window already has.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use overterm_git::program::{Git, GitError};
use overterm_git::refs::Branch;
use overterm_platform::process::Cancel;

use crate::pull_request::{State, Summary};
use crate::stack::{self, BranchStack, Parent, ParentSource, RestackOutcome, RestackStep};

/// The repository's trunk: `origin/HEAD`'s branch, read as `origin/main`
/// where the remote has it, else the main worktree's branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trunk {
    pub name: String,
    pub reference: String,
}

impl Trunk {
    /// Which ref the trunk is, from the base found, the remotes there are
    /// and whether `refs/remotes/origin/<base>` exists.
    pub fn choose(base: &str, remotes: &[String], origin_has: bool) -> Trunk {
        if let Some((remote, name)) = overterm_git::state::split_remote_branch(base, remotes)
            && remotes.contains(&remote)
        {
            return Trunk { reference: format!("refs/remotes/{remote}/{name}"), name };
        }
        let reference = if origin_has {
            format!("refs/remotes/origin/{base}")
        } else {
            format!("refs/heads/{base}")
        };
        Trunk { name: base.to_owned(), reference }
    }

    pub fn read(git: &Git, root: &Path, cancel: &Cancel) -> Option<Trunk> {
        let base = crate::merged::find_base(git, root, cancel)?;
        let remotes = git
            .run(root, &overterm_git::push_remote::REMOTES_ARGUMENTS, cancel)
            .map(|it| overterm_git::push_remote::parse_remotes(&it.text))
            .unwrap_or_default();
        let origin = format!("refs/remotes/origin/{base}");
        let origin_has =
            git.run(root, &["rev-parse", "--verify", "--quiet", &origin], cancel).is_ok();
        Some(Trunk::choose(&base, &remotes, origin_has))
    }
}

/// `reference`'s commit, none when there is none.
pub fn tip(git: &Git, root: &Path, reference: &str, cancel: &Cancel) -> Option<String> {
    let commit = format!("{reference}^{{commit}}");
    let sha = git
        .run(root, &["rev-parse", "--verify", "--quiet", &commit], cancel)
        .ok()?
        .text
        .trim()
        .to_owned();
    (!sha.is_empty()).then_some(sha)
}

/// `git merge-base --is-ancestor`: 0 yes, 1 no; anything else counted as
/// yes — a branch is never flagged on a read that failed.
pub fn is_ancestor(
    git: &Git,
    root: &Path,
    ancestor: &str,
    descendant: &str,
    cancel: &Cancel,
) -> bool {
    match git.run(root, &["merge-base", "--is-ancestor", ancestor, descendant], cancel) {
        Ok(_) => true,
        Err(GitError::Failed { status, .. }) => status != Some(1),
        Err(_) => true,
    }
}

/// Where `branch`'s own commits start on `parent` as it was: the fork point
/// the parent's reflog knows, else their merge base, else — the parent gone
/// — its pull request's last head.
pub fn old_base(
    git: &Git,
    root: &Path,
    branch: &str,
    parent: &str,
    parent_head: Option<&str>,
    cancel: &Cancel,
) -> Option<String> {
    let read = |arguments: &[&str]| -> Option<String> {
        let sha = git.run(root, arguments, cancel).ok()?.text.trim().to_owned();
        (!sha.is_empty()).then_some(sha)
    };
    let (parent_ref, branch_ref) = (format!("refs/heads/{parent}"), format!("refs/heads/{branch}"));
    if tip(git, root, &parent_ref, cancel).is_some() {
        if let Some(fork) = read(&["merge-base", "--fork-point", &parent_ref, &branch_ref]) {
            return Some(fork);
        }
        if let Some(base) = read(&["merge-base", &parent_ref, &branch_ref]) {
            return Some(base);
        }
    }
    let head = parent_head?;
    tip(git, root, head, cancel)?;
    read(&["merge-base", head, &branch_ref])
}

/// One branch's parent without a pull request — Create Pull Request's
/// default base: git config's, else the nearest branch below it; none when
/// that is the trunk.
pub fn parent_of(
    git: &Git,
    root: &Path,
    branch: &str,
    trunk: &Trunk,
    cancel: &Cancel,
) -> Option<Parent> {
    let config = git
        .run(root, &stack::CONFIG_ARGUMENTS, cancel)
        .map(|it| stack::parse_config(&it.text))
        .unwrap_or_default();
    if let Some(configured) = config.get(branch) {
        return (configured.name != trunk.name && configured.name != branch)
            .then(|| configured.clone());
    }
    let names: HashSet<String> = git
        .run(root, &["for-each-ref", "--format=%(refname:short)", "refs/heads"], cancel)
        .map(|it| it.text.split('\n').filter(|it| !it.is_empty()).map(str::to_owned).collect())
        .unwrap_or_default();
    let log = ancestry_log(git, root, branch, &trunk.reference, cancel);
    let found = stack::ancestry_parent(branch, &log, &names)?;
    (found != trunk.name).then(|| Parent::new(&found, ParentSource::Ancestry))
}

fn ancestry_log(git: &Git, root: &Path, branch: &str, trunk_ref: &str, cancel: &Cancel) -> String {
    let arguments = stack::ancestry_arguments(branch, trunk_ref);
    let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
    git.run(root, &words, cancel).map(|it| it.text).unwrap_or_default()
}

/// What the stacks are now.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub trunk: Option<Trunk>,
    pub stacks: Vec<BranchStack>,
    /// Every local branch's parent, as found.
    pub parents: BTreeMap<String, Parent>,
}

impl Snapshot {
    pub fn stack_containing(&self, branch: &str) -> Option<&BranchStack> {
        self.stacks.iter().find(|it| it.rows.iter().any(|row| row.branch == branch))
    }
}

/// Reads what the stacks derive from: the config keys (one call), the
/// ancestry of the branches nothing else places (one `log` each, kept by
/// the tips), and whether each stacked branch still has its parent's tip in
/// its history (one `merge-base --is-ancestor` each, kept by both tips).
#[derive(Debug, Default)]
pub struct StackReader {
    ancestry: HashMap<String, (String, Option<String>)>,
    ancestors: HashMap<String, bool>,
}

impl StackReader {
    /// `branches`: as Overgit read them, newest first.
    pub fn read(
        &mut self,
        git: &Git,
        root: &Path,
        branches: &[Branch],
        pull_requests: &BTreeMap<String, Summary>,
        cancel: &Cancel,
    ) -> Snapshot {
        let Some(trunk) = Trunk::read(git, root, cancel) else { return Snapshot::default() };
        let locals: Vec<&Branch> =
            branches.iter().filter(|it| !it.remote).take(stack::MAX_BRANCHES).collect();
        let names: Vec<String> = locals.iter().map(|it| it.name.clone()).collect();
        let mut tips: HashMap<&str, &str> = HashMap::new();
        for branch in &locals {
            tips.entry(branch.name.as_str()).or_insert(branch.sha.as_str());
        }
        let config = git
            .run(root, &stack::CONFIG_ARGUMENTS, cancel)
            .map(|it| stack::parse_config(&it.text))
            .unwrap_or_default();
        let trunk_tip = tip(git, root, &trunk.reference, cancel).unwrap_or_default();
        let mut sorted = names.clone();
        sorted.sort();
        let every_tip = format!(
            "{}|{trunk_tip}",
            sorted
                .iter()
                .map(|it| format!("{it}={}", tips.get(it.as_str()).unwrap_or(&"")))
                .collect::<Vec<_>>()
                .join(",")
        );
        let local_set: HashSet<String> = names.iter().cloned().collect();
        let mut found = BTreeMap::new();
        for branch in names.iter().filter(|it| **it != trunk.name) {
            let placed = pull_requests
                .get(branch)
                .is_some_and(|pr| pr.state != State::Closed && pr.base.is_some())
                || config.contains_key(branch);
            if placed {
                continue;
            }
            if let Some((key, parent)) = self.ancestry.get(branch)
                && *key == every_tip
            {
                if let Some(parent) = parent {
                    found.insert(branch.clone(), parent.clone());
                }
                continue;
            }
            let log = ancestry_log(git, root, branch, &trunk.reference, cancel);
            let parent = stack::ancestry_parent(branch, &log, &local_set);
            self.ancestry.insert(branch.clone(), (every_tip.clone(), parent.clone()));
            if let Some(parent) = parent {
                found.insert(branch.clone(), parent);
            }
        }
        let parents = stack::parents(&names, &trunk.name, pull_requests, &config, &found);
        let shaped = stack::stacks(&names, &trunk.name, &parents, pull_requests, &HashSet::new());
        let mut restack = HashSet::new();
        for (branch, onto) in stack::restack_candidates(&shaped) {
            let onto_tip = if onto == trunk.name {
                Some(trunk_tip.clone())
            } else {
                tip(git, root, &format!("refs/heads/{onto}"), cancel)
            };
            let Some(onto_tip) = onto_tip.filter(|it| !it.is_empty()) else { continue };
            let key = format!(
                "{onto_tip}..{}",
                tips.get(branch.as_str()).copied().unwrap_or(branch.as_str())
            );
            let contained = match self.ancestors.get(&key) {
                Some(kept) => *kept,
                None => {
                    let contained =
                        is_ancestor(git, root, &onto_tip, &format!("refs/heads/{branch}"), cancel);
                    if self.ancestors.len() > 2_000 {
                        self.ancestors.clear();
                    }
                    self.ancestors.insert(key, contained);
                    contained
                }
            };
            if !contained {
                restack.insert(branch);
            }
        }
        let stacks = stack::stacks(&names, &trunk.name, &parents, pull_requests, &restack);
        Snapshot { trunk: Some(trunk), stacks, parents }
    }
}

/// The branches whose upstream holds commits a restack makes again: someone
/// may have fetched them. Unreadable counts as pushed.
pub fn pushed(
    git: &Git,
    root: &Path,
    steps: &[RestackStep],
    branches: &[Branch],
    cancel: &Cancel,
) -> Vec<String> {
    let mut pushed = Vec::new();
    for step in steps {
        let Some(reference) = branches.iter().find(|it| !it.remote && it.name == step.branch)
        else {
            continue;
        };
        let Some(upstream) = reference.upstream.as_ref().filter(|_| !reference.gone) else {
            continue;
        };
        let range = format!("{}..refs/remotes/{upstream}", step.old_base);
        let count = git
            .run(root, &["rev-list", "--count", &range], cancel)
            .ok()
            .and_then(|it| it.text.trim().parse::<i64>().ok());
        if count.is_none_or(|it| it > 0) {
            pushed.push(step.branch.clone());
        }
    }
    pushed
}

const QUIET: [&str; 2] = ["-c", "core.hooksPath=/dev/null"];
const EDITORS: [(&str, &str); 2] = [("GIT_EDITOR", "true"), ("GIT_SEQUENCE_EDITOR", "true")];

/// A stack's branches rebased onto their parents, bottom up — all of them,
/// or none. Each rebase runs in a scratch worktree of Overterm's on a
/// detached HEAD, so no checkout of the person's is touched while it runs;
/// the branches move only once every rebase is done, each compared with the
/// tip it had; a conflict aborts and moves nothing. `worktrees`: each
/// branch's checkout, where one has it checked out; `scratch`: the folder
/// the scratch worktree is made in.
pub fn restack(
    git: &Git,
    repo: &Path,
    steps: &[RestackStep],
    worktrees: &BTreeMap<String, PathBuf>,
    scratch: &Path,
    cancel: &Cancel,
) -> RestackOutcome {
    let Some(first) = steps.first() else { return RestackOutcome::Done(BTreeMap::new()) };
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |it| it.subsec_nanos());
    let place = scratch.join(format!("overterm-restack-{}-{stamp:08x}", std::process::id()));
    let place_text = place.to_string_lossy().into_owned();
    let run = |arguments: &[&str], folder: &Path| -> Result<String, GitError> {
        let words: Vec<&str> = QUIET.iter().chain(arguments).copied().collect();
        git.run_with(folder, &words, &EDITORS, None, cancel).map(|it| it.text)
    };
    if let Err(error) =
        run(&["worktree", "add", "--detach", "--quiet", &place_text, &first.tip], repo)
    {
        return RestackOutcome::Failed {
            branch: None,
            message: format!("A scratch checkout couldn’t be made: {error}"),
        };
    }
    let remove_scratch = || {
        let _ = git.run_with(
            repo,
            &["worktree", "remove", "--force", &place_text],
            &[],
            Some(Duration::from_secs(30)),
            cancel,
        );
        let _ = std::fs::remove_dir_all(&place);
        let _ =
            git.run_with(repo, &["worktree", "prune"], &[], Some(Duration::from_secs(30)), cancel);
    };
    let mut rebased: BTreeMap<String, String> = BTreeMap::new();
    for step in steps {
        let base = match rebased.get(&step.onto) {
            Some(moved) => moved.clone(),
            None => match tip(git, repo, &step.onto_ref, cancel) {
                Some(tip) => tip,
                None => {
                    remove_scratch();
                    return RestackOutcome::Failed {
                        branch: Some(step.branch.clone()),
                        message: format!("{} couldn’t be read.", step.onto),
                    };
                }
            },
        };
        let done = run(&["switch", "--detach", "--quiet", &step.tip], &place)
            .and_then(|_| run(&["rebase", "--quiet", "--onto", &base, &step.old_base], &place));
        if let Err(error) = done {
            let files: Vec<String> = git
                .run(&place, &["diff", "--name-only", "--diff-filter=U"], cancel)
                .map(|it| {
                    it.text.split('\n').filter(|it| !it.is_empty()).map(str::to_owned).collect()
                })
                .unwrap_or_default();
            let _ = run(&["rebase", "--abort"], &place);
            remove_scratch();
            if !files.is_empty() {
                return RestackOutcome::Conflict {
                    branch: step.branch.clone(),
                    onto: step.onto.clone(),
                    files,
                    steps: steps.to_vec(),
                };
            }
            return RestackOutcome::Failed {
                branch: Some(step.branch.clone()),
                message: error.to_string(),
            };
        }
        let Some(head) = tip(git, &place, "HEAD", cancel) else {
            remove_scratch();
            return RestackOutcome::Failed {
                branch: Some(step.branch.clone()),
                message: "The rebase left no commit to read.".to_owned(),
            };
        };
        rebased.insert(step.branch.clone(), head);
    }
    remove_scratch();
    // Every rebase is done: the branches move, each from the tip it had.
    let mut moved: Vec<(&RestackStep, String)> = Vec::new();
    for step in steps {
        let Some(new) = rebased.get(&step.branch) else { continue };
        let checkout = worktrees.get(&step.branch).map(PathBuf::as_path);
        if let Some(problem) =
            move_branch(git, repo, &step.branch, &step.tip, new, checkout, cancel)
        {
            for (done, new) in moved.iter().rev() {
                let checkout = worktrees.get(&done.branch).map(PathBuf::as_path);
                let _ = move_branch(git, repo, &done.branch, new, &done.tip, checkout, cancel);
            }
            return RestackOutcome::Failed { branch: Some(step.branch.clone()), message: problem };
        }
        moved.push((step, new.clone()));
    }
    RestackOutcome::Done(rebased)
}

/// One branch from `old` to `new`: its checkout's `reset --keep` where it is
/// checked out, else `update-ref` against `old`. None when it moved.
pub fn move_branch(
    git: &Git,
    repo: &Path,
    branch: &str,
    old: &str,
    new: &str,
    checkout: Option<&Path>,
    cancel: &Cancel,
) -> Option<String> {
    let reference = format!("refs/heads/{branch}");
    if tip(git, repo, &reference, cancel).as_deref() != Some(old) {
        return Some(format!("{branch} moved while it was being restacked; run Restack again."));
    }
    let done = match checkout {
        Some(checkout) => {
            let head = git
                .run(checkout, &["symbolic-ref", "--quiet", "HEAD"], cancel)
                .map(|it| it.text.trim().to_owned());
            if head.as_deref().ok() != Some(reference.as_str()) {
                return Some(format!(
                    "{branch} is no longer checked out in {}.",
                    checkout.display()
                ));
            }
            git.run_with(
                checkout,
                &["reset", "--keep", "--quiet", new],
                &[],
                Some(Duration::from_secs(60)),
                cancel,
            )
        }
        None => git.run_with(
            repo,
            &["update-ref", "-m", "restack (Overterm)", &reference, new, old],
            &[],
            Some(Duration::from_secs(30)),
            cancel,
        ),
    };
    done.err().map(|error| format!("{branch} couldn’t be moved: {error}"))
}
