//! A checkout's roots, and all that is said of one, read from the disk and by git. It takes
//! as long as it takes: never on the thread that draws.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use overterm_git::{status, worktree};
use overterm_platform::watch::Change;
use overterm_terraform::card::{Beside, Card, Twin};
use overterm_terraform::cause::{Chains, ChangedLines};
use overterm_terraform::disk::{Checkout, Root};
use overterm_terraform::list::{List, inherited};
use overterm_terraform::marked::{About, Badge, Files, Judged, Marked};
use overterm_terraform::plan::Plan;
use overterm_terraform::roots::{self, Folder, LIST, Listing};
use overterm_terraform::version::{Tool, Version};
use overterm_terraform_run::Terraform as Program;
use overterm_terraform_run::session::Place;

use crate::known::Shared;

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
}

impl Overview {
    /// `None` where neither git nor the disk can list what is there.
    pub fn read(shared: &Shared, top: &Path) -> Option<Self> {
        let checkout = Checkout::open(top, &shared.home)?;
        let git = |asked: &[&str]| shared.git(checkout.top(), asked);
        let listing = match git(&LIST) {
            Some(listed) => Listing::read(listed.as_bytes()),
            None => checkout.walk()?,
        };
        let read = checkout.read(&listing);
        let folders = roots::guess(&listing, &read);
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
        if let Some(marked) = shared.marked().filter(|it| !it.is_nothing()) {
            overview.judge_all(shared, &marked);
        }
        Some(overview)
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
        shared.learn(|states| {
            for (path, root) in &read {
                states.learn(marked, &self.about(path, root, profile.as_deref(), &[]));
            }
        });
        let states = shared.states(marked);
        let badges = read.iter().filter_map(|(path, root)| {
            let about = self.about(path, root, profile.as_deref(), &states);
            Some((path.clone(), marked.judge(&about).badge()?))
        });
        self.badges = badges.collect();
        self.marks.extend(marked.misread().map(|it| format!("Settings: {it}.")));
        let unmet = marked.unmet(self.checkout.top());
        if !unmet.is_empty() {
            let named: Vec<_> = unmet.iter().map(|it| name(it)).collect();
            let named = named.join(", ");
            self.marks.push(format!("Marked in terraform.roots, and no folder here: {named}"));
        }
    }

    fn about<'a>(
        &'a self,
        path: &'a str,
        root: &'a Root,
        profile: Option<&'a str>,
        states: &'a [overterm_terraform::backend::Identity],
    ) -> About<'a> {
        About {
            checkout: self.checkout.top(),
            root: path,
            workspace: root.workspace.name(),
            files: Files::Of(root),
            var_files: &[],
            profile,
            is_terragrunts: roots::is_terragrunts(&self.folders),
            states,
        }
    }

    /// What the marks say of the root at `path` now, in `workspace` where that isn't the
    /// selected one. `files` are the values that a run is told to take.
    pub fn judge(
        &self,
        shared: &Shared,
        marked: &Marked,
        path: &str,
        workspace: Option<&str>,
        files: &[String],
    ) -> Judged {
        let profile = shared.variable("AWS_PROFILE");
        let states = shared.states(marked);
        let root = self.checkout.root(path);
        let empty = Root::default();
        let mut about =
            self.about(path, root.as_ref().unwrap_or(&empty), profile.as_deref(), &states);
        if root.is_none() {
            (about.files, about.workspace) = (Files::NotRead, None);
        }
        about.workspace = workspace.or(about.workspace);
        about.var_files = files;
        marked.judge(&about)
    }

    /// The root at `path` with all that its card says. `None` where it can't be read, or
    /// nobody knows yet what the person has marked.
    pub async fn open(&self, shared: &Shared, path: &str, files: &[String]) -> Option<Opened> {
        let marked = shared.marked()?;
        let root = self.checkout.root(path)?;
        shared.learn(|states| {
            let profile = shared.variable("AWS_PROFILE");
            states.learn(&marked, &self.about(path, &root, profile.as_deref(), &[]));
        });
        let judged = self.judge(shared, &marked, path, None, files);
        let selected = root.workspace.name();
        let others = root.local_workspaces.iter().filter(|it| Some(it.as_str()) != selected);
        let others =
            others.map(|name| (name.clone(), self.judge(shared, &marked, path, Some(name), files)));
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
        let values = values(&folder, &root);
        Some(Opened { path: path.to_owned(), root, card, cannot, version, values })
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
    /// More than anybody chooses from in a menu.
    const MOST: usize = 40;
    let all = folder.read_dir().into_iter().flatten().flatten();
    let named = all.filter_map(|it| it.file_name().into_string().ok());
    let is_one = |it: &String| it.ends_with(".tfvars") || it.ends_with(".tfvars.json");
    let mut named: Vec<_> =
        named.filter(is_one).filter(|it| !root.var_files.contains(it)).collect();
    named.sort();
    named.truncate(MOST);
    named
}

/// Why each thing in a plan goes, by the lines that say it.
pub(crate) fn chains(shared: &Shared, plan: &Plan, place: &Place, files: &[String]) -> Chains {
    let Some(checkout) = Checkout::open(&place.checkout, &shared.home) else {
        return Chains::default();
    };
    let git = |asked: &[&str]| shared.git(checkout.top(), asked);
    let base = git(&["merge-base", "HEAD", "refs/remotes/origin/HEAD"]);
    let base = base.map(|it| it.trim().to_owned()).filter(|it| !it.is_empty());
    let diff = git(&ChangedLines::arguments(base.as_deref().unwrap_or("HEAD"), &place.root));
    let changed = ChangedLines::read(&diff.unwrap_or_default());
    Chains::of(plan, &checkout.sources(&place.root, files), &changed)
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

fn slashed(path: &Path) -> String {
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
