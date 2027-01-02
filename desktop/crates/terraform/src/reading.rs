//! A checkout's roots, and all that is said of one, read from the disk and by git. It takes
//! as long as it takes: never on the thread that draws.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use overterm_git::{status, worktree};
use overterm_platform::watch::Change;
use overterm_terraform::card::{Beside, Card, Twin};
use overterm_terraform::cause::{Chains, ChangedLines, Sources};
use overterm_terraform::disk::{Checkout, Root};
use overterm_terraform::list::{List, inherited};
use overterm_terraform::marked::{About, Badge, Files, Judged, Marked};
use overterm_terraform::plan::Plan;
use overterm_terraform::review::{self, Why};
use overterm_terraform::roots::{self, Folder, LIST, Listing};
use overterm_terraform::version::{Tool, Version};
use overterm_terraform_run::session::Place;
use overterm_terraform_run::{Terraform as Program, is_backends};

use crate::known::Shared;
use crate::plan::sentence;

/// The badges of so many roots are read for the list; those of others once they are opened.
const JUDGED: usize = 300;

/// A checkout, as it was a moment ago.
pub(crate) struct Overview {
    pub checkout: Checkout,
    /// `main @ 1c55b2d`.
    pub at: Option<String>,
    pub folders: Vec<Folder>,
    pub list: List,
    pub badges: BTreeMap<String, Badge>,
    /// What the person's shell changes for every root here.
    pub inherited: Vec<String>,
    /// What the panel says once, quietly: marks that lead nowhere or mean nothing.
    pub marks: Vec<String>,
    /// The other worktrees, by what the panel calls them.
    others: Vec<(String, Checkout)>,
}

/// A workspace, and what a person should know before they go there.
pub(crate) type Named = (String, Option<Badge>);

/// One root, as it was a moment ago.
pub(crate) struct Opened {
    pub path: String,
    pub root: Root,
    pub card: Card,
    /// Why Overterm can neither plan nor apply here, whatever the root says.
    pub cannot: Option<String>,
    pub version: Option<Version>,
    /// Files with values that no run takes by itself, by name.
    pub values: Vec<String>,
    /// Files that may hold the backend's settings, for an init, by name.
    pub backends: Vec<String>,
    /// What there is to know of its other workspaces that are here, by name.
    pub others: Vec<Named>,
    /// Its test files, by their paths from its folder.
    pub tests: Vec<String>,
}

/// What there is of Terraform in a checkout.
pub(crate) struct Listed {
    pub checkout: Checkout,
    listing: Listing,
    read: roots::Read,
    pub folders: Vec<Folder>,
}

impl Listed {
    /// `None` where neither git nor the disk can list what is there.
    pub fn read(shared: &Shared, top: &Path) -> Option<Self> {
        let checkout = Checkout::open(top, &shared.home)?;
        let listing = match shared.git(checkout.top(), &LIST) {
            Some(listed) => Listing::read(listed.as_bytes()),
            None => checkout.walk()?,
        };
        let read = checkout.read(&listing);
        let folders = roots::guess(&listing, &read);
        Some(Self { checkout, listing, read, folders })
    }

    /// The roots that `changed` touches, which may add one that isn't here.
    pub fn touched(&self, changed: &[String]) -> BTreeMap<String, Why> {
        let listing = self.listing.clone().with(changed.iter().map(String::as_str));
        let folders = roots::guess(&listing, &self.read);
        review::touched(&folders, &self.read, changed.iter().map(String::as_str))
    }
}

impl Overview {
    /// `None` where neither git nor the disk can list what is there.
    pub fn read(shared: &Shared, top: &Path) -> Option<Self> {
        Some(Self::of(shared, Listed::read(shared, top)?))
    }

    pub fn of(shared: &Shared, listed: Listed) -> Self {
        let Listed { checkout, listing, read, folders } = listed;
        let git = |asked: &[&str]| shared.git(checkout.top(), asked);
        let is_any = !folders.is_empty();
        let ask = |asked: &[&str]| is_any.then(|| git(asked)).flatten();
        let changed = ask(&["status", "--porcelain=v1", "-z", "--untracked-files=all"]);
        // From the repository's top, which the checkout's is.
        let changed = status::porcelain(&changed.unwrap_or_default());
        let changed = changed.iter().flat_map(|it| [Some(&it.path), it.original.as_ref()]);
        let changed = changed.flatten().map(String::as_str);
        let list = List::of(&folders, &read, changed, listing.is_cut);
        let worktrees = ask(&["worktree", "list", "--porcelain"]).unwrap_or_default();
        let others = worktree::parse(&worktrees).into_iter().filter(|it| !it.bare);
        let others = others.filter_map(|it| {
            Some((it.display_name(), Checkout::open(it.path.as_ref(), &shared.home)?))
        });
        let others = others.filter(|(_, it)| it.top() != checkout.top()).collect();
        let named = ask(&["rev-parse", "--abbrev-ref", "HEAD"]);
        let commit = ask(&["rev-parse", "--short", "HEAD"]);
        let at = commit.map(|commit| {
            let named = named.unwrap_or_default();
            match named.trim() {
                "" | "HEAD" => commit.trim().to_owned(),
                branch => format!("{branch} @ {}", commit.trim()),
            }
        });
        let mut overview = Self {
            at,
            folders,
            list,
            badges: BTreeMap::new(),
            inherited: inherited(|name| shared.variable(name)),
            marks: Vec::new(),
            others,
            checkout,
        };
        match shared.judge.marked() {
            Some(marked) if marked.is_nothing() => {}
            Some(marked) => overview.judge_all(shared, &marked),
            // Each says it in its card. A badge on every one would say nothing of any.
            None => overview.marks.push(
                "What you have marked as production isn’t read, or part of it is nothing that \
                 can be read: every root counts as production. See Settings."
                    .to_owned(),
            ),
        }
        overview
    }

    fn judge_all(&mut self, shared: &Shared, marked: &Marked) {
        let profile = shared.variable("AWS_PROFILE");
        let read: Vec<(String, Root)> = self
            .list
            .roots()
            .take(JUDGED)
            .filter_map(|row| Some((row.path.clone(), self.checkout.root(&row.path)?)))
            .collect();
        // First what each says itself: another may be on the same state.
        for (path, root) in &read {
            shared.judge.learn(&self.about(path, root, profile.as_deref()));
        }
        let badges = read.iter().filter_map(|(path, root)| {
            let judged = shared.judge.judge(&self.about(path, root, profile.as_deref()));
            Some((path.clone(), judged.badge()?))
        });
        self.badges = badges.collect();
        let unmet = marked.unmet(self.checkout.top());
        if !unmet.is_empty() {
            let named: Vec<_> = unmet.iter().map(|it| name(it)).collect();
            let named = named.join(", ");
            self.marks.push(format!("Marked in terraform.roots, and no folder here: {named}"));
        }
    }

    fn about<'a>(&'a self, path: &'a str, root: &'a Root, profile: Option<&'a str>) -> About<'a> {
        About {
            checkout: self.checkout.top(),
            root: path,
            workspace: root.workspace.name(),
            files: Files::Of(root),
            var_files: &[],
            profile,
            is_terragrunts: roots::is_terragrunts(&self.folders),
            states: &[],
        }
    }

    /// What the marks say of the root at `path` now, in `workspace` where that isn't the
    /// selected one. `files` are the values that a run is told to take.
    pub fn judge(
        &self,
        shared: &Shared,
        path: &str,
        workspace: Option<&str>,
        files: &[String],
    ) -> Judged {
        let profile = shared.variable("AWS_PROFILE");
        let root = self.checkout.root(path);
        let empty = Root::default();
        let mut about = self.about(path, root.as_ref().unwrap_or(&empty), profile.as_deref());
        if root.is_none() {
            (about.files, about.workspace) = (Files::NotRead, None);
        }
        about.workspace = workspace.or(about.workspace);
        about.var_files = files;
        shared.judge.judge(&about)
    }

    /// The root at `path` with all that its card says. `None` where it can't be read.
    pub async fn open(&self, shared: &Shared, path: &str, files: &[String]) -> Option<Opened> {
        let root = self.checkout.root(path)?;
        let judged = self.judge(shared, path, None, files);
        let selected = root.workspace.name();
        let others = root.local_workspaces.iter().filter(|it| Some(it.as_str()) != selected);
        let others = others.map(|name| (name.clone(), self.judge(shared, path, Some(name), files)));
        let others: Vec<(String, Judged)> = others.collect();
        let twins = self.twins(path, selected);

        let folder = self.folder(path);
        let is_pinned = root.wanted.pin.is_some();
        let (mut cannot, mut version, mut runs) = (None, None, Tool::Terraform);
        match shared.program(&folder, is_pinned).await {
            Ok(program) => {
                version = shared.version(&program, is_pinned).await;
                runs = tool(&program);
                if root.tofu.is_some() && runs == Tool::Terraform {
                    cannot = Some("This root is OpenTofu's, and Overterm runs terraform.".into());
                }
            }
            Err(why) => cannot = Some(why),
        }
        let card = Card::of(
            &root,
            Beside {
                folder: &folder,
                twins: &twins,
                runs,
                version: version.as_ref(),
                judged: &judged,
                others: &others,
            },
        );
        let others = others.into_iter().map(|(name, it)| (name, it.badge())).collect();
        let values = values(&folder, &root);
        // A state in a file has nothing to be told.
        let has_backend = root.config.backend.as_ref().is_some_and(|it| it.kind != "local");
        let backends = if has_backend { files_in(&folder, is_backends) } else { Vec::new() };
        let tests = self.checkout.tests(&folder, None).unwrap_or_default();
        let tests = tests.files.into_iter().map(|it| it.path).collect();
        let path = path.to_owned();
        Some(Opened { path, root, card, cannot, version, values, backends, others, tests })
    }

    /// The workspaces that the backend has of a root, which is asked with the person's
    /// credentials.
    pub async fn workspaces(
        &self,
        shared: &Shared,
        path: &str,
        files: &[String],
    ) -> Result<Vec<Named>, String> {
        let root = self.checkout.root(path).ok_or("The root can’t be read.")?;
        let program = shared.program(&self.folder(path), root.wanted.pin.is_some()).await?;
        let names = program.workspaces().await;
        let names = names.map_err(|why| format!("The workspaces can’t be listed: {why}."))?;
        let badge = |name: &String| self.judge(shared, path, Some(name), files).badge();
        Ok(names.into_iter().map(|name| (name.clone(), badge(&name))).collect())
    }

    /// Has the root be in that workspace from now on.
    pub async fn select(&self, shared: &Shared, path: &str, name: &str) -> Result<(), String> {
        let root = self.checkout.root(path).ok_or("The root can’t be read.")?;
        let program = shared.program(&self.folder(path), root.wanted.pin.is_some()).await?;
        program.select(&root, name).await.map_err(|why| sentence(&why.to_string()))
    }

    fn twins(&self, path: &str, workspace: Option<&str>) -> Vec<Twin> {
        self.others.iter().filter_map(|(name, it)| it.twin(name, path, workspace)).collect()
    }

    /// Another worktree that has the state which this root, that has none, looks for.
    pub fn state_elsewhere(&self, path: &str) -> Option<String> {
        let root = self.checkout.root(path)?;
        let lacks = root.has_local_state == Some(false);
        if !lacks {
            return None;
        }
        let twins = self.twins(path, root.workspace.name());
        twins.into_iter().find(|it| it.has_state).map(|it| it.worktree)
    }

    /// This checkout and the repository's others, by their names.
    pub fn trees(&self) -> Vec<(String, PathBuf)> {
        let own = [("here".to_owned(), self.checkout.top().to_owned())];
        let others = self.others.iter().map(|(name, it)| (name.clone(), it.top().to_owned()));
        own.into_iter().chain(others).collect()
    }

    pub fn folder(&self, path: &str) -> PathBuf {
        self.checkout.top().join(path)
    }

    pub fn place(&self, path: &str, root: &Root) -> Place {
        Place {
            checkout: self.checkout.top().to_owned(),
            root: path.to_owned(),
            workspace: root.workspace.name().unwrap_or_default().to_owned(),
        }
    }

    /// The root that a folder or a file is in, from the innermost out.
    pub fn root_of(&self, inside: &Path) -> Option<String> {
        let real = inside.canonicalize().ok()?;
        let path = real.strip_prefix(self.checkout.top()).ok()?;
        let above = path.ancestors().take(64);
        let above: Vec<String> = above.map(slashed).collect();
        above.into_iter().find(|it| self.list.roots().any(|row| row.path == *it))
    }
}

fn values(folder: &Path, root: &Root) -> Vec<String> {
    let is_one = |it: &str| it.ends_with(".tfvars") || it.ends_with(".tfvars.json");
    files_in(folder, |it| is_one(it) && !root.var_files.iter().any(|own| own == it))
}

fn files_in(folder: &Path, is_one: impl Fn(&str) -> bool) -> Vec<String> {
    /// More than anybody chooses from in a menu.
    const MOST: usize = 40;
    let all = folder.read_dir().into_iter().flatten().flatten();
    let named = all.filter_map(|it| it.file_name().into_string().ok());
    let mut named: Vec<_> = named.filter(|it| is_one(it)).collect();
    named.sort();
    named.truncate(MOST);
    named
}

/// What the code has to say of a plan.
#[derive(Default)]
pub(crate) struct Reading {
    /// Why each thing goes, by the lines that say it.
    pub chains: Chains,
    /// Where each block is.
    pub sources: Sources,
    pub branch: Option<String>,
}

impl Reading {
    pub fn of(shared: &Shared, plan: &Plan, place: &Place, files: &[String]) -> Self {
        let Some(checkout) = Checkout::open(&place.checkout, &shared.home) else {
            return Self::default();
        };
        let git = |asked: &[&str]| shared.git(checkout.top(), asked);
        let base = git(&["merge-base", "HEAD", "refs/remotes/origin/HEAD"]);
        let base = base.map(|it| it.trim().to_owned()).filter(|it| !it.is_empty());
        let diff = git(&ChangedLines::arguments(base.as_deref().unwrap_or("HEAD"), &place.root));
        let changed = ChangedLines::read(&diff.unwrap_or_default());
        let sources = checkout.sources(&place.root, files);
        let branch = git(&["rev-parse", "--abbrev-ref", "HEAD"]).map(|it| it.trim().to_owned());
        let branch = branch.filter(|it| !matches!(&**it, "" | "HEAD"));
        Self { chains: Chains::of(plan, &sources, &changed), sources, branch }
    }
}

pub(crate) fn tool(program: &Program) -> Tool {
    match program.program().file_stem().is_some_and(|it| it == "tofu") {
        true => Tool::OpenTofu,
        false => Tool::Terraform,
    }
}

pub(crate) fn name(path: &str) -> String {
    if path.is_empty() { ".".into() } else { overterm_terraform::said::escaped(path).into() }
}

pub(crate) fn slashed(path: &Path) -> String {
    let parts = path.components().map(|it| it.as_os_str().to_string_lossy());
    parts.collect::<Vec<_>>().join("/")
}

/// Whether what changed says something else of a root. A provider that init fetches is a
/// thousand files, and none of them does.
pub(crate) fn is_ours(change: &Change) -> bool {
    match change {
        Change::Item(item) => is_named_ours(&item.path) || item.is_folder && item.came_or_went(),
        Change::In(_) | Change::Rescan(_) => true,
        Change::Unwatched { .. } | Change::RootGone(_) => false,
    }
}

fn is_named_ours(path: &Path) -> bool {
    let Some(file) = path.file_name().map(|it| it.to_string_lossy()) else { return false };
    let is_in = |name: &str| path.components().any(|it| it == Component::Normal(name.as_ref()));
    if is_in(".terraform") {
        return ["environment", "terraform.tfstate", "modules.json"].contains(&&*file);
    }
    if is_in(".git") {
        return file == "HEAD";
    }
    const ENDS: [&str; 7] =
        [".tf", ".tf.json", ".tofu", ".tfvars", ".tfvars.json", ".hcl", ".tfstate"];
    ENDS.iter().any(|end| file.ends_with(end)) || file.starts_with(".terraform")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_says_something_of_a_root_is_read_again_for() {
        for ours in [
            "/a/main.tf",
            "/a/prod.tfvars",
            "/a/.terraform.lock.hcl",
            "/a/.terraform/environment",
            "/a/.terraform/modules/modules.json",
            "/a/.git/HEAD",
            "/a/.terraform-version",
        ] {
            assert!(is_named_ours(ours.as_ref()), "{ours}");
        }
        for others in [
            "/a/.terraform/providers/registry.terraform.io/x/LICENSE.hcl",
            "/a/.git/index",
            "/a/src/main.rs",
        ] {
            assert!(!is_named_ours(others.as_ref()), "{others}");
        }
    }
}
