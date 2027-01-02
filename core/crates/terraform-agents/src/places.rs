//! Where a call works: the checkout of its pane, the roots there, and the one that is meant.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use overterm_bridge::{Call, ToolError};
use overterm_git::worktree;
use overterm_platform::process::Cancel;
use overterm_terraform::disk::{Checkout, NotOurs, Root};
use overterm_terraform::roots::{self, Folder, Kind, LIST, Listing};
use overterm_terraform::said::escaped;
use overterm_terraform_run::session::Place;
use overterm_terraform_run::{Asked, Terraform};

use crate::{About, Agents, Files, Host, Mark, Marks};

/// The checkout of a call, as it is now.
#[derive(Clone)]
pub(crate) struct Here {
    pub(crate) checkout: Checkout,
    /// Everything of Terraform's, by path.
    pub(crate) folders: Vec<Folder>,
    /// The roots that call each module.
    pub(crate) callers: BTreeMap<String, BTreeSet<String>>,
    /// There are more than were listed.
    pub(crate) is_cut: bool,
}

/// One root of it, read now.
pub(crate) struct At {
    /// From the checkout's top.
    pub(crate) path: String,
    pub(crate) folder: PathBuf,
    pub(crate) root: Root,
    pub(crate) mark: Mark,
}

impl At {
    pub(crate) fn name(&self) -> String {
        name(&self.path)
    }

    /// That it is production, or counts as it, in words. `None` where it isn't.
    pub(crate) fn production(&self) -> Option<String> {
        let words = match self.mark {
            Mark { is_not_known: true, .. } => {
                "counts as production, for it can't be told whether the person has marked it"
            }
            Mark { is_production: true, .. } => "is production",
            _ => return None,
        };
        Some(format!("{} {words}", self.name()))
    }

    /// Terraform would read a root of OpenTofu's as another one.
    pub(crate) fn is_terraforms(&self) -> Result<(), ToolError> {
        self.root.tofu.as_ref().map_or(Ok(()), |tofu| {
            Err(ToolError::refused(format!(
                "{} is OpenTofu's ({tofu}), and Overterm runs terraform.",
                self.name()
            )))
        })
    }

    /// "envs/dev · workspace default · s3 · acme/net.tfstate".
    pub(crate) fn title(&self) -> String {
        let production = if self.mark.is_production { " · PRODUCTION" } else { "" };
        format!("{} · workspace {} · {}{production}", self.name(), self.workspace(), self.backend())
    }

    pub(crate) fn workspace(&self) -> String {
        let named = self.root.workspace.name().map(|name| escaped(name).into_owned());
        named.unwrap_or_else(|| "(no workspace's name)".to_owned())
    }

    pub(crate) fn backend(&self) -> String {
        let backend = self.root.backend();
        let workspace = self.root.workspace.name().unwrap_or_default();
        backend
            .map_or_else(|| "a backend that can't be told".to_owned(), |it| it.summary(workspace))
    }
}

pub(crate) fn name(path: &str) -> String {
    if path.is_empty() { ".".to_owned() } else { escaped(path).into_owned() }
}

/// What git says, or that it says nothing.
impl Agents {
    pub(crate) fn git(&self, call: &Call, checkout: &Checkout, asked: &[&str]) -> Option<String> {
        self.git_in(call, checkout.top(), asked)
    }

    pub(crate) fn git_in(&self, call: &Call, folder: &Path, asked: &[&str]) -> Option<String> {
        let cancel = Cancel::new();
        let press = cancel.clone();
        let _given_up = call.on_cancel(move || press.cancel());
        let said = self.git.as_ref()?.run(folder, asked, &cancel).ok()?;
        (!said.cut).then_some(said.text)
    }

    pub(crate) fn here(&self, call: &Call) -> Result<Here, ToolError> {
        let top = self.host.checkout(call.pane()).ok_or_else(|| {
            ToolError::refused(
                "The tf_ tools work on the checkout of the pane you run in, and this call came \
                 from none Overterm knows.",
            )
        })?;
        let unread = || ToolError::refused("Your checkout isn't one that Overterm can list.");
        let here = Here::read(&top, &self.home, |asked| self.git_in(call, &top, asked));
        let here = here.ok_or_else(unread)?;
        // A root is production by its state too, which may be known by another root alone:
        // the one that is marked. So each is asked about, whichever the call is about.
        if matches!(self.host.marks(), Marks::These(_)) {
            for root in here.roots() {
                self.at(&here, &root.path);
            }
        }
        Ok(here)
    }

    /// What is said of the root at `path` now.
    pub(crate) fn at(&self, here: &Here, path: &str) -> Option<At> {
        at(&*self.host, self.profile.as_deref(), here, path)
    }

    /// The root that a call names, or the only one there is.
    pub(crate) fn root(&self, call: &Call, here: &Here, tool: &str) -> Result<At, ToolError> {
        let path = here.named(call, tool, false)?;
        let gone = || ToolError::refused(format!("{} can't be read.", name(&path)));
        self.at(here, &path).ok_or_else(gone)
    }

    /// The terraform that runs in the folder at `path`.
    pub(crate) fn terraform(
        &self,
        call: &Call,
        here: &Here,
        path: &str,
    ) -> Result<Terraform, ToolError> {
        let is_pinned = here.checkout.root(path).is_some_and(|root| root.wanted.pin.is_some());
        let setting = self.host.program();
        let asked = Asked { setting: setting.as_deref(), is_pinned };
        let folder = here.checkout.top().join(path);
        let found = call.wait(self.runs.find(&folder, asked))?;
        found.map_err(|why| ToolError::refused(format!("Terraform can't be run: {why}.")))
    }

    /// The other worktrees of the same repository, the main one first.
    pub(crate) fn worktrees(&self, call: &Call, here: &Here) -> Vec<Checkout> {
        let listed = self.git(call, &here.checkout, &["worktree", "list", "--porcelain"]);
        let all = worktree::parse(&listed.unwrap_or_default());
        let opened = all
            .iter()
            .filter(|one| !one.bare)
            .filter_map(|one| Checkout::open(one.path.as_ref(), &self.home));
        opened.filter(|one| one.top() != here.checkout.top()).collect()
    }
}

/// The root at `path`, read and judged now.
pub(crate) fn at(host: &dyn Host, profile: Option<&str>, here: &Here, path: &str) -> Option<At> {
    let root = here.checkout.root(path)?;
    let folder = here.checkout.top().join(path);
    let about = here.about(path, Files::Of(&root), root.workspace.name(), profile);
    let mark = host.mark(&about);
    Some(At { path: path.to_owned(), folder, root, mark })
}

impl Here {
    /// The checkout at `top`, listed by `git` there or, where that can't, by its folders.
    /// `None` where neither can.
    pub(crate) fn read(
        top: &Path,
        home: &Path,
        git: impl Fn(&[&str]) -> Option<String>,
    ) -> Option<Self> {
        let checkout = Checkout::open(top, home)?;
        let listing = match git(&LIST) {
            Some(listed) => Listing::read(listed.as_bytes()),
            None => checkout.walk()?,
        };
        let read = checkout.read(&listing);
        let folders = roots::guess(&listing, &read);
        let roots = folders.iter().filter(|it| it.kind == Kind::Root).map(|it| &*it.path);
        let callers = roots::callers(roots, &roots::calls(&read));
        let callers = callers.into_iter().map(|(module, by)| {
            (module, by.into_iter().map(str::to_owned).collect::<BTreeSet<_>>())
        });
        Some(Self { checkout, callers: callers.collect(), is_cut: listing.is_cut, folders })
    }

    pub(crate) fn about<'a>(
        &'a self,
        root: &'a str,
        files: Files<'a>,
        workspace: Option<&'a str>,
        profile: Option<&'a str>,
    ) -> About<'a> {
        let is_terragrunts = roots::is_terragrunts(&self.folders);
        let checkout = self.checkout.top();
        About {
            checkout,
            root,
            workspace,
            files,
            var_files: &[],
            profile,
            is_terragrunts,
            states: &[],
        }
    }

    pub(crate) fn roots(&self) -> impl Iterator<Item = &Folder> {
        self.folders.iter().filter(|folder| folder.kind == Kind::Root)
    }

    /// The path of the folder that a call is about: one of the roots, or with `is_any` a
    /// module too.
    pub(crate) fn named(&self, call: &Call, tool: &str, is_any: bool) -> Result<String, ToolError> {
        let names = || self.roots().map(|root| name(&root.path)).collect::<Vec<_>>().join(", ");
        if let Some(named) = argument(call, "root") {
            let path = self.checkout.named_folder(named).map_err(|why| not_ours(named, why))?;
            let is_one = |one: &&Folder| one.path == path && (is_any || one.kind == Kind::Root);
            return match self.folders.iter().find(is_one) {
                Some(found) => Ok(found.path.clone()),
                None if is_any => Err(ToolError::refused(format!(
                    "{} has no Terraform configuration.",
                    name(&path)
                ))),
                None => Err(ToolError::refused(format!(
                    "{} isn't a root of this checkout: {}.",
                    name(&path),
                    names()
                ))),
            };
        }
        let mut roots = self.roots();
        match (roots.next(), roots.next()) {
            (Some(only), None) => Ok(only.path.clone()),
            (None, _) => Err(ToolError::refused("No Terraform roots in this checkout.")),
            _ => Err(ToolError::arguments(format!("{tool} needs “root”: one of {}.", names()))),
        }
    }

    pub(crate) fn place(&self, at: &At) -> Place {
        Place {
            checkout: self.checkout.top().to_owned(),
            root: at.path.clone(),
            workspace: at.root.workspace.name().unwrap_or_default().to_owned(),
        }
    }
}

/// A text that says something.
pub(crate) fn argument<'c>(call: &'c Call, name: &str) -> Option<&'c str> {
    call.text(name).map(str::trim).filter(|text| !text.is_empty())
}

pub(crate) fn not_ours(named: &str, why: NotOurs) -> ToolError {
    let said = format!("“{}”: {why}.", escaped(named));
    match why {
        NotOurs::NoPath => ToolError::arguments(said),
        _ => ToolError::refused(said),
    }
}
