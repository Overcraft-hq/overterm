//! Stacked branches (Swift's `BranchStack` and its parts): a chain of
//! branches, each built on the one below, each with its own pull request
//! whose base is the branch below. **Derived, never kept**: a branch's
//! parent is its pull request's base, else git config's (`gh`'s
//! `gh-merge-base`, git-town's `parent` — read, never written), else the
//! nearest branch below it in its own history. And what is done with a
//! stack: a restack's plan, refusals, question and outcome, Push Stack, the
//! retarget offers, what an agent's `git_stack` says.

use std::collections::{BTreeMap, HashMap, HashSet};

use overterm_git::refs::Branch;

use crate::pull_request::{Overall, State, Summary};

/// Where a branch's parent was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParentSource {
    PullRequest,
    GhMergeBase,
    GitTown,
    Ancestry,
}

impl ParentSource {
    pub fn name(self) -> &'static str {
        match self {
            ParentSource::PullRequest => "pullRequest",
            ParentSource::GhMergeBase => "ghMergeBase",
            ParentSource::GitTown => "gitTown",
            ParentSource::Ancestry => "ancestry",
        }
    }

    /// How the row's tooltip and an agent's answer say where it came from.
    pub fn said(self) -> &'static str {
        match self {
            ParentSource::PullRequest => "its pull request's base",
            ParentSource::GhMergeBase => "git config branch.<name>.gh-merge-base",
            ParentSource::GitTown => "git config git-town-branch.<name>.parent",
            ParentSource::Ancestry => "the nearest branch below it in its history",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parent {
    pub name: String,
    pub source: ParentSource,
}

impl Parent {
    pub fn new(name: &str, source: ParentSource) -> Parent {
        Parent { name: name.to_owned(), source }
    }
}

/// The config keys stack tools write, read in one call; exit 1 when
/// nothing matches is an answer.
pub const CONFIG_ARGUMENTS: [&str; 3] =
    ["config", "--get-regexp", r"^(branch\..*\.gh-merge-base|git-town-branch\..*\.parent)$"];

fn is_blank(c: char) -> bool {
    c.is_whitespace() && !matches!(c, '\n'..='\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

fn is_newline(c: char) -> bool {
    matches!(c, '\n'..='\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

/// `branch.feature/x.gh-merge-base main` → feature/x's parent is main;
/// gh's key over git-town's when a branch has both.
pub fn parse_config(output: &str) -> BTreeMap<String, Parent> {
    let (mut gh, mut town) = (BTreeMap::new(), BTreeMap::new());
    for line in output.split(is_newline).filter(|it| !it.is_empty()) {
        let Some((key, value)) = line.split_once(' ') else { continue };
        let value = value.trim_matches(is_blank);
        if value.is_empty() {
            continue;
        }
        if let Some(name) =
            key.strip_prefix("branch.").and_then(|it| it.strip_suffix(".gh-merge-base"))
        {
            if !name.is_empty() {
                gh.insert(name.to_owned(), value.to_owned());
            }
        } else if let Some(name) =
            key.strip_prefix("git-town-branch.").and_then(|it| it.strip_suffix(".parent"))
            && !name.is_empty()
        {
            town.insert(name.to_owned(), value.to_owned());
        }
    }
    let mut parents: BTreeMap<String, Parent> = town
        .into_iter()
        .map(|(name, value)| (name, Parent::new(&value, ParentSource::GitTown)))
        .collect();
    parents.extend(
        gh.into_iter().map(|(name, value)| (name, Parent::new(&value, ParentSource::GhMergeBase))),
    );
    parents
}

/// How far back a branch is walked.
pub const ANCESTRY_DEPTH: usize = 200;

/// A branch's first-parent commits the trunk hasn't, newest first, each
/// with the local branches on it.
pub fn ancestry_arguments(branch: &str, trunk_ref: &str) -> Vec<String> {
    vec![
        "log".to_owned(),
        "--first-parent".to_owned(),
        "--format=%H%x00%D".to_owned(),
        "--decorate-refs=refs/heads/".to_owned(),
        format!("--max-count={ANCESTRY_DEPTH}"),
        format!("refs/heads/{branch}"),
        format!("^{trunk_ref}"),
        "--".to_owned(),
    ]
}

/// The parent the walk found: none when it met no other branch before the
/// trunk's history. Its own tip is passed over; of several branches on one
/// commit, the first by name.
pub fn ancestry_parent(branch: &str, log: &str, locals: &HashSet<String>) -> Option<String> {
    for line in log.split('\n').filter(|it| !it.is_empty()).skip(1) {
        let Some((_, decorations)) = line.split_once('\0') else { continue };
        if decorations.is_empty() {
            continue;
        }
        let mut found: Vec<String> = decorations
            .split(',')
            .filter(|it| !it.is_empty())
            .map(|part| {
                let name = part.trim_matches(is_blank);
                name.strip_prefix("HEAD -> ").unwrap_or(name).to_owned()
            })
            .filter(|name| name != branch && name != "HEAD" && locals.contains(name))
            .collect();
        found.sort();
        if let Some(name) = found.into_iter().next() {
            return Some(name);
        }
    }
    None
}

/// One branch of a stack, as a row draws it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StackRow {
    pub branch: String,
    /// The branch below, as found — a merged one included.
    pub parent: Parent,
    /// What it is restacked onto: the parent, or past a merged one the first
    /// branch below that isn't (the trunk at the bottom).
    pub onto: String,
    /// 0 for the bottom of the stack.
    pub depth: usize,
    pub pull_request: Option<Summary>,
    /// The branch below moved (or merged) since this one was built on it.
    pub needs_restack: bool,
    /// Its pull request still goes into a branch whose pull request merged:
    /// the base to offer instead.
    pub retarget: Option<String>,
}

impl StackRow {
    pub fn parent_merged(&self) -> bool {
        self.parent.name != self.onto
    }
}

/// A stack: a branch on the trunk and those built on it, depth first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchStack {
    pub trunk: String,
    pub rows: Vec<StackRow>,
}

impl BranchStack {
    pub fn bottom(&self) -> &str {
        self.rows.first().map_or(&self.trunk, |it| &it.branch)
    }

    pub fn branches(&self) -> Vec<String> {
        self.rows.iter().map(|it| it.branch.clone()).collect()
    }

    pub fn needs_restack(&self) -> bool {
        self.rows.iter().any(|it| it.needs_restack)
    }

    pub fn row(&self, branch: &str) -> Option<&StackRow> {
        self.rows.iter().find(|it| it.branch == branch)
    }
}

/// Branches whose parent is looked for, newest first.
pub const MAX_BRANCHES: usize = 60;

/// Each local branch's parent by the order above; the trunk has none. A
/// pull request counts while open or merged, and only from this repository.
pub fn parents(
    locals: &[String],
    trunk: &str,
    pull_requests: &BTreeMap<String, Summary>,
    config: &BTreeMap<String, Parent>,
    ancestry: &BTreeMap<String, String>,
) -> BTreeMap<String, Parent> {
    let mut parents = BTreeMap::new();
    for branch in locals.iter().filter(|it| *it != trunk) {
        let from_pr = pull_requests
            .get(branch)
            .filter(|pr| pr.state != State::Closed)
            .and_then(|pr| pr.base.as_ref())
            .filter(|base| *base != branch);
        let parent = if let Some(base) = from_pr {
            Parent::new(base, ParentSource::PullRequest)
        } else if let Some(configured) = config.get(branch).filter(|it| it.name != *branch) {
            configured.clone()
        } else if let Some(found) = ancestry.get(branch).filter(|it| *it != branch) {
            Parent::new(found, ParentSource::Ancestry)
        } else {
            Parent::new(trunk, ParentSource::Ancestry)
        };
        parents.insert(branch.clone(), parent);
    }
    parents
}

fn is_merged(branch: &str, pull_requests: &BTreeMap<String, Summary>) -> bool {
    pull_requests.get(branch).is_some_and(|it| it.state == State::Merged)
}

/// What `branch` is restacked onto: its parent, past every merged one, the
/// trunk when the walk ends there or nowhere. Loops end.
pub fn onto(
    branch: &str,
    parents: &BTreeMap<String, Parent>,
    trunk: &str,
    pull_requests: &BTreeMap<String, Summary>,
) -> String {
    let mut seen: HashSet<String> = HashSet::from([branch.to_owned()]);
    let mut current = parents.get(branch).map_or(trunk.to_owned(), |it| it.name.clone());
    while current != trunk && is_merged(&current, pull_requests) {
        let Some(next) = parents.get(&current).map(|it| it.name.clone()) else { break };
        if !seen.insert(current.clone()) {
            break;
        }
        current = next;
    }
    if is_merged(&current, pull_requests) { trunk.to_owned() } else { current }
}

/// The stacks the parents make: every tree of unmerged local branches
/// standing on the trunk (or on a branch that isn't local) with a branch on
/// top of another — or one alone whose parent merged under it. `restack`:
/// the branches whose `onto` isn't in their history. Children by name; a
/// cycle is cut where it closes.
pub fn stacks(
    locals: &[String],
    trunk: &str,
    parents: &BTreeMap<String, Parent>,
    pull_requests: &BTreeMap<String, Summary>,
    restack: &HashSet<String>,
) -> Vec<BranchStack> {
    let local: HashSet<&str> = locals.iter().map(String::as_str).collect();
    let live: Vec<&String> =
        locals.iter().filter(|it| *it != trunk && !is_merged(it, pull_requests)).collect();
    let below: HashMap<&str, String> =
        live.iter().map(|it| (it.as_str(), onto(it, parents, trunk, pull_requests))).collect();
    let mut children: HashMap<String, Vec<String>> = HashMap::new();
    let mut roots: Vec<String> = Vec::new();
    for branch in &live {
        let under = below.get(branch.as_str()).cloned().unwrap_or_else(|| trunk.to_owned());
        if under == trunk
            || !local.contains(under.as_str())
            || is_merged(&under, pull_requests)
            || !below.contains_key(under.as_str())
        {
            roots.push((*branch).clone());
        } else {
            children.entry(under).or_default().push((*branch).clone());
        }
    }
    let mut placed: HashSet<String> = HashSet::new();
    let walk = |root: &str, placed: &mut HashSet<String>| -> Vec<StackRow> {
        let mut rows = Vec::new();
        let mut pending = vec![(root.to_owned(), 0_usize)];
        while let Some((branch, depth)) = pending.pop() {
            if !placed.insert(branch.clone()) {
                continue;
            }
            let parent = parents
                .get(&branch)
                .cloned()
                .unwrap_or_else(|| Parent::new(trunk, ParentSource::Ancestry));
            let under = below.get(branch.as_str()).cloned().unwrap_or_else(|| trunk.to_owned());
            let pr = pull_requests.get(&branch).cloned();
            let live = pr.as_ref().is_some_and(|it| it.state.is_live());
            let retarget = (live
                && pr.as_ref().and_then(|it| it.base.as_deref()) == Some(parent.name.as_str())
                && parent.name != under)
                .then(|| under.clone());
            rows.push(StackRow {
                branch: branch.clone(),
                parent,
                onto: under,
                depth,
                pull_request: pr,
                needs_restack: restack.contains(&branch),
                retarget,
            });
            let mut kids = children.get(&branch).cloned().unwrap_or_default();
            kids.sort();
            for kid in kids.into_iter().rev() {
                pending.push((kid, depth + 1));
            }
        }
        rows
    };
    let mut stacks = Vec::new();
    roots.sort();
    for root in &roots {
        let rows = walk(root, &mut placed);
        let alone = rows.len() == 1 && !(rows[0].parent_merged() && rows[0].parent.name != trunk);
        if !rows.is_empty() && !alone {
            stacks.push(BranchStack { trunk: trunk.to_owned(), rows });
        }
    }
    let mut rest: Vec<&String> = live.clone();
    rest.sort();
    for branch in rest {
        if placed.contains(branch.as_str()) {
            continue;
        }
        let rows = walk(branch, &mut placed);
        if rows.len() > 1 {
            stacks.push(BranchStack { trunk: trunk.to_owned(), rows });
        }
    }
    stacks
}

/// The branches whose `onto` git is asked about: every row standing on
/// another branch, or on the trunk because its parent merged.
pub fn restack_candidates(stacks: &[BranchStack]) -> Vec<(String, String)> {
    stacks
        .iter()
        .flat_map(|stack| {
            stack
                .rows
                .iter()
                .filter(|row| row.onto != stack.trunk || row.parent_merged())
                .map(|row| (row.branch.clone(), row.onto.clone()))
        })
        .collect()
}

/// One branch's rebase: the commits after `old_base` up to `tip`, put on
/// `onto`'s new tip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestackStep {
    pub branch: String,
    pub onto: String,
    /// What `onto` is read as when it isn't rewritten itself.
    pub onto_ref: String,
    /// The commit it was built on — where its own commits start.
    pub old_base: String,
    /// Its tip now, before anything moves.
    pub tip: String,
}

impl RestackStep {
    /// The same rebase typed by hand, in the branch's checkout.
    pub fn command(&self) -> String {
        let base: String = self.old_base.chars().take(12).collect();
        format!("git rebase --onto {} {base} {}", self.onto, self.branch)
    }
}

/// The branches a restack rewrites, bottom up: each that needs it, and every
/// branch above one that is rewritten.
pub fn restack_branches(stack: &BranchStack) -> Vec<String> {
    let mut rewritten: HashSet<&str> = HashSet::new();
    let mut order = Vec::new();
    for row in &stack.rows {
        if row.needs_restack || rewritten.contains(row.onto.as_str()) {
            rewritten.insert(&row.branch);
            order.push(row.branch.clone());
        }
    }
    order
}

/// The steps, bottom up. `tips` and `old_bases` are read before anything
/// moves; a branch missing either is left out, and so is what stands on it.
pub fn restack_steps(
    stack: &BranchStack,
    trunk_ref: &str,
    tips: &BTreeMap<String, String>,
    old_bases: &BTreeMap<String, String>,
) -> Vec<RestackStep> {
    let mut steps = Vec::new();
    let mut skipped: HashSet<String> = HashSet::new();
    for branch in restack_branches(stack) {
        let Some(row) = stack.row(&branch) else { continue };
        let (Some(tip), Some(old_base)) = (tips.get(&branch), old_bases.get(&branch)) else {
            skipped.insert(branch);
            continue;
        };
        if skipped.contains(&row.onto) {
            skipped.insert(branch);
            continue;
        }
        let onto_ref = if row.onto == stack.trunk {
            trunk_ref.to_owned()
        } else {
            format!("refs/heads/{}", row.onto)
        };
        steps.push(RestackStep {
            branch,
            onto: row.onto.clone(),
            onto_ref,
            old_base: old_base.clone(),
            tip: tip.clone(),
        });
    }
    steps
}

/// A checkout a restack would rewrite the branch of, as it stands.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RestackCheckout {
    pub branch: String,
    pub path: String,
    pub dirty: bool,
    /// A merge, rebase, cherry-pick or revert stopped half way there.
    pub in_progress: Option<String>,
    /// What works there: an agent, a command running in a pane.
    pub busy: Vec<String>,
}

/// Why a restack doesn't start, each said with what to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RestackRefusal {
    NothingToDo,
    Uncommitted { branch: String, path: String },
    InProgress { branch: String, path: String, what: String },
    Busy { branch: String, path: String, what: Vec<String> },
}

/// A path with the home folder said as `~`.
fn place(path: &str, home: Option<&str>) -> String {
    match home.filter(|it| !it.is_empty()) {
        Some(home) if path == home => "~".to_owned(),
        Some(home) => path
            .strip_prefix(home)
            .filter(|rest| rest.starts_with('/'))
            .map_or_else(|| path.to_owned(), |rest| format!("~{rest}")),
        None => path.to_owned(),
    }
}

impl RestackRefusal {
    /// The sentence; `home` is said as `~`.
    pub fn sentence(&self, home: Option<&str>) -> String {
        match self {
            RestackRefusal::NothingToDo => {
                "Every branch is already on the one below it.".to_owned()
            }
            RestackRefusal::Uncommitted { branch, path } => format!(
                "{branch} has uncommitted changes in {}. Commit them first: a restack never stashes your work.",
                place(path, home)
            ),
            RestackRefusal::InProgress { branch, path, what } => format!(
                "{branch}'s checkout ({}) is in the middle of a {}. Continue or abort it first.",
                place(path, home),
                what.to_lowercase()
            ),
            RestackRefusal::Busy { branch, path, what } => format!(
                "{branch} is checked out in {}, where {} {} working. Rewriting the branch under it would change its files mid-work; wait until it is done.",
                place(path, home),
                what.join(", "),
                if what.len() == 1 { "is" } else { "are" }
            ),
        }
    }

    /// Every refusal, in the plan's order; empty when it may go.
    pub fn check(steps: &[RestackStep], checkouts: &[RestackCheckout]) -> Vec<RestackRefusal> {
        if steps.is_empty() {
            return vec![RestackRefusal::NothingToDo];
        }
        let mut refusals = Vec::new();
        for step in steps {
            for checkout in checkouts.iter().filter(|it| it.branch == step.branch) {
                let (branch, path) = (step.branch.clone(), checkout.path.clone());
                if let Some(what) = &checkout.in_progress {
                    refusals.push(RestackRefusal::InProgress {
                        branch: branch.clone(),
                        path: path.clone(),
                        what: what.clone(),
                    });
                }
                if checkout.dirty {
                    refusals.push(RestackRefusal::Uncommitted {
                        branch: branch.clone(),
                        path: path.clone(),
                    });
                }
                if !checkout.busy.is_empty() {
                    refusals.push(RestackRefusal::Busy {
                        branch,
                        path,
                        what: checkout.busy.clone(),
                    });
                }
            }
        }
        refusals
    }
}

/// What the restack's sheet says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestackQuestion {
    pub title: String,
    pub detail: String,
    /// Branches already pushed: the bottom's name is typed to go on.
    pub typed_name: Option<String>,
}

impl RestackQuestion {
    /// `pushed`: the branches whose upstream has commits the restack makes again.
    pub fn make(
        stack: &BranchStack,
        steps: &[RestackStep],
        pushed: &[String],
        note: Option<&str>,
    ) -> RestackQuestion {
        let lines: Vec<String> = steps
            .iter()
            .map(|step| {
                format!(
                    "• {} onto {}{}",
                    step.branch,
                    step.onto,
                    if pushed.contains(&step.branch) { " — pushed" } else { "" }
                )
            })
            .collect();
        let count = if steps.len() == 1 {
            "1 branch".to_owned()
        } else {
            format!("{} branches", steps.len())
        };
        let mut detail = format!("Rewrites {count}, bottom up:\n{}", lines.join("\n"));
        detail += "\n\nEach is rebased in a scratch checkout of Overterm's; the branches move only once every one is done. A conflict moves none of them.";
        if !pushed.is_empty() {
            let one = pushed.len() == 1;
            detail += &format!(
                "\n\n{} {} pushed: whoever fetched {} keeps the old commits, and the next push needs Push Stack (--force-with-lease). Type {} to go on.",
                pushed.join(", "),
                if one { "was" } else { "were" },
                if one { "it" } else { "them" },
                stack.bottom()
            );
        }
        if let Some(note) = note {
            detail += &format!("\n\n{note}");
        }
        RestackQuestion {
            title: format!("Restack {}'s stack?", stack.bottom()),
            detail,
            typed_name: (!pushed.is_empty()).then(|| stack.bottom().to_owned()),
        }
    }
}

/// How a restack ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RestackOutcome {
    /// Every branch moved: each one's new tip.
    Done(BTreeMap<String, String>),
    /// A rebase stopped on conflicts; nothing was moved.
    Conflict { branch: String, onto: String, files: Vec<String>, steps: Vec<RestackStep> },
    /// git refused something else; nothing was moved (or it was put back).
    Failed { branch: Option<String>, message: String },
}

impl RestackOutcome {
    pub fn title(&self) -> String {
        match self {
            RestackOutcome::Done(moved) if moved.len() == 1 => "Restacked 1 branch".to_owned(),
            RestackOutcome::Done(moved) => format!("Restacked {} branches", moved.len()),
            RestackOutcome::Conflict { branch, onto, .. } => {
                format!("Restack stopped at {branch}: conflicts with {onto}")
            }
            RestackOutcome::Failed { branch: Some(branch), .. } => {
                format!("Couldn’t restack {branch}")
            }
            RestackOutcome::Failed { branch: None, .. } => "Couldn’t restack".to_owned(),
        }
    }

    /// What the alert says under the title.
    pub fn detail(&self) -> String {
        match self {
            RestackOutcome::Done(moved) => format!(
                "{} moved. Push Stack sends them (--force-with-lease).",
                moved.keys().cloned().collect::<Vec<_>>().join(", ")
            ),
            RestackOutcome::Conflict { branch, files, steps, .. } => {
                let mut listed = files
                    .iter()
                    .take(12)
                    .map(|it| format!("• {it}"))
                    .collect::<Vec<_>>()
                    .join("\n");
                if files.len() > 12 {
                    listed += &format!("\n…and {} more", files.len() - 12);
                }
                format!(
                    "Conflicting files in {branch}:\n{listed}\n\nThe rebase was aborted and nothing moved: every branch is where it was. To resolve it by hand, run these in order, each in its branch's checkout, resolving as git stops:\n{}",
                    steps
                        .iter()
                        .map(|it| format!("  {}", it.command()))
                        .collect::<Vec<_>>()
                        .join("\n")
                )
            }
            RestackOutcome::Failed { message, .. } => {
                format!("{message}\n\nNothing moved: every branch is where it was.")
            }
        }
    }
}

/// What an agent's `git_stack` says.
pub fn stack_text(stacks: &[BranchStack], current: Option<&str>) -> String {
    if stacks.is_empty() {
        return "No stacked branches: no local branch is built on another (by its pull request's base, git config's gh-merge-base or git-town parent, or its history).".to_owned();
    }
    let mut lines = Vec::new();
    for stack in stacks {
        lines.push(format!(
            "Stack on {} (bottom {}){}:",
            stack.trunk,
            stack.bottom(),
            if stack.needs_restack() { " — needs restack" } else { "" }
        ));
        for row in &stack.rows {
            let mut words = format!("{}{}", "  ".repeat(row.depth + 1), row.branch);
            if Some(row.branch.as_str()) == current {
                words += " (your checkout)";
            }
            words += &format!(" ← {}", row.parent.name);
            if row.parent_merged() {
                words += &format!(" (merged; restacks onto {})", row.onto);
            }
            words += &format!(" [{}]", row.parent.source.said());
            if let Some(pr) = &row.pull_request {
                words += &format!(" · #{} {}", pr.number, pr.state.name());
                if let Some(decision) = pr.review_decision {
                    words +=
                        &format!(", review {}", decision.raw().to_lowercase().replace('_', " "));
                }
                match pr.checks.overall() {
                    Overall::Failing => words += ", CI failing",
                    Overall::Pending => words += ", CI running",
                    Overall::Passing => words += ", CI passing",
                    Overall::None => {}
                }
                if let Some(base) = &pr.base {
                    words += &format!(", base {base}");
                }
            } else {
                words += " · no pull request";
            }
            if row.needs_restack {
                words += " · needs restack";
            }
            if let Some(retarget) = &row.retarget {
                words += &format!(" · its pull request's base should become {retarget}");
            }
            lines.push(words);
        }
    }
    lines.push(
        "Restacking and pushing are the person's (Overgit ▸ Branches); this tool only reads."
            .to_owned(),
    );
    lines.join("\n")
}

/// Push Stack's one branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Push {
    pub branch: String,
    pub arguments: Vec<String>,
    /// Replaces what the remote has (a lease); else it is published.
    pub forced: bool,
}

/// Push Stack: each branch bottom up — one with an upstream with
/// `--force-with-lease`, one without published to `remote` with its upstream
/// set. Never run without its own question.
pub fn push_plan(
    stack: &BranchStack,
    branches: &[Branch],
    remotes: &[String],
    remote: Option<&str>,
) -> (Vec<Push>, Vec<String>) {
    let (mut pushes, mut skipped) = (Vec::new(), Vec::new());
    for row in &stack.rows {
        let reference = branches.iter().find(|it| !it.remote && it.name == row.branch);
        let tracked = reference
            .filter(|it| !it.gone)
            .and_then(|it| it.upstream.as_deref())
            .and_then(|upstream| overterm_git::state::split_remote_branch(upstream, remotes))
            .filter(|(remote, _)| remotes.contains(remote));
        if let Some((upstream_remote, target)) = tracked {
            pushes.push(Push {
                branch: row.branch.clone(),
                arguments: overterm_git::failure::force_push_arguments(
                    &upstream_remote,
                    &row.branch,
                    &target,
                ),
                forced: true,
            });
        } else if let Some(remote) = remote {
            pushes.push(Push {
                branch: row.branch.clone(),
                arguments: overterm_git::push_remote::push_arguments(remote, &row.branch, true),
                forced: false,
            });
        } else {
            skipped.push(row.branch.clone());
        }
    }
    (pushes, skipped)
}

/// The sheet's words: every branch and the command it gets.
pub fn push_detail(pushes: &[Push], skipped: &[String]) -> String {
    let mut lines: Vec<String> = pushes
        .iter()
        .map(|it| format!("• {}: git {}", it.branch, it.arguments.join(" ")))
        .collect();
    if !skipped.is_empty() {
        lines.push(format!("Not pushed — no remote to say where: {}", skipped.join(", ")));
    }
    format!(
        "Each branch is pushed in turn, bottom up. --force-with-lease replaces the remote's branch only if nobody pushed there since this checkout last fetched it; if someone did, that branch is refused and said.\n\n{}",
        lines.join("\n")
    )
}

/// After a lower pull request merged: the next one's base offered to move to
/// what is below it now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Retarget {
    pub number: i64,
    pub branch: String,
    pub from: String,
    pub to: String,
}

impl Retarget {
    /// `gh pr edit <n> --base <to>`.
    pub fn arguments(&self) -> Vec<String> {
        vec![
            "pr".to_owned(),
            "edit".to_owned(),
            self.number.to_string(),
            "--base".to_owned(),
            self.to.clone(),
        ]
    }

    pub fn title(&self) -> String {
        format!("Retarget #{} onto {}?", self.number, self.to)
    }

    pub fn detail(&self) -> String {
        format!(
            "{from}'s pull request merged, and #{number} ({branch}) still goes into {from}. Its base becomes {to} on GitHub: the pull request then shows only {branch}'s own commits once it is restacked.\n\nEquals: gh {arguments}",
            from = self.from,
            number = self.number,
            branch = self.branch,
            to = self.to,
            arguments = self.arguments().join(" ")
        )
    }
}

pub fn retarget_offers(stacks: &[BranchStack]) -> Vec<Retarget> {
    stacks
        .iter()
        .flat_map(|stack| stack.rows.iter())
        .filter_map(|row| {
            Some(Retarget {
                number: row.pull_request.as_ref()?.number,
                branch: row.branch.clone(),
                from: row.parent.name.clone(),
                to: row.retarget.clone()?,
            })
        })
        .collect()
}
