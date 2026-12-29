//! A terraform that Overterm didn't start and that writes a state: one that somebody typed
//! in a terminal, or a script's or an agent's there. An apply trusts a plan by its age, so
//! every plan of that state is old by it, and where nobody can say which state it was, every
//! plan of the checkout.

use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;

use overterm_terraform::backend::Identity;
use overterm_terraform::command::Command;
use overterm_terraform::disk::checkout_at;
use overterm_terraform::running::Process;

use crate::log::{By, Log, Went, What};
use crate::session::{Place, Session};
use crate::turns::Shared;

/// What it writes, as far as anybody can say.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wrote {
    State(Place, Identity),
    /// Some state of the checkout with this top.
    Checkout(PathBuf),
}

/// Whether `command` writes a state, or may. A test makes real things and keeps a state of
/// its own; an unlock changes none.
pub fn writes_a_state(command: &Command) -> bool {
    let is_spared = matches!(command.operation.as_deref(), Some("force-unlock" | "test"));
    command.is_write() && (command.moves_state || !is_spared)
}

impl Wrote {
    /// What a `process` that runs is at. `None` where nobody can say in which checkout.
    pub fn by(process: &Process, home: &Path) -> Option<Self> {
        let folder = process.folder.as_deref()?;
        let (command, selects) = (&process.command, process.selects.as_ref());
        let Some(inner) = inner(folder, command.folder.as_deref()) else {
            return Self::near(folder, command, home);
        };
        let whole = Self::near(&inner, command, home);
        // Terragrunt's own are of many, and it makes the settings of each.
        let is_plain = !command.is_everywhere && !command.is_unsettled && !command.moves_state;
        let is_one = is_plain && matches!(&*command.tool, "terraform" | "tofu");
        // Another workspace than the one it is in.
        let is_its = command.operation.as_deref() != Some("workspace delete");
        let one = selects.filter(|_| is_one && is_its).and_then(|selects| {
            if selects.data_dir.is_some() || command.data_dir.is_some() {
                // What its init wrote down is elsewhere.
                return None;
            }
            let (checkout, folder) = checkout_at(&inner, home)?;
            let path = below(checkout.top(), &folder)?;
            let root = checkout.root(&path)?;
            let named = selects.workspace.as_deref().or(command.workspace.as_deref());
            let workspace = named.or(root.workspace.name())?.to_owned();
            let identity = root.backend()?.identity(&workspace, &folder)?;
            let place = Place { checkout: checkout.top().to_owned(), root: path, workspace };
            Some(Self::State(place, identity))
        });
        one.or(whole)
    }

    /// What `command` is at that was given in `folder`, by its words alone: a variable of the
    /// shell's may have taken it to another workspace, so it is some state of the checkout.
    pub fn near(folder: &Path, command: &Command, home: &Path) -> Option<Self> {
        let inner = command.folder.as_deref().map(|inner| folder.join(inner));
        let of = |folder: &Path| Some(checkout_at(folder, home)?.0.top().to_owned());
        inner.and_then(|it| of(&it)).or_else(|| of(folder)).map(Self::Checkout)
    }

    fn place(&self) -> Place {
        match self {
            Self::State(place, _) => place.clone(),
            Self::Checkout(top) => {
                let (root, workspace) = Default::default();
                Place { checkout: top.clone(), root, workspace }
            }
        }
    }
}

/// The folder it is about, where it works in `folder` and was given `-chdir=named`.
/// Terraform goes there itself and says so to the system, sooner or later: `None` where
/// nobody can tell whether it has.
fn inner(folder: &Path, named: Option<&str>) -> Option<PathBuf> {
    let Some(named) = named.map(Path::new) else { return Some(folder.to_owned()) };
    if named.components().any(|it| it == Component::ParentDir) {
        return None;
    }
    let joined = folder.join(named);
    let plain: PathBuf = named.components().filter(|it| *it != Component::CurDir).collect();
    match joined.is_dir() {
        true => Some(joined),
        false => folder.ends_with(plain).then(|| folder.to_owned()),
    }
}

fn below(top: &Path, folder: &Path) -> Option<String> {
    let parts = folder.strip_prefix(top).ok()?.components();
    let parts: Option<Vec<_>> = parts.map(|it| it.as_os_str().to_str()).collect();
    Some(parts?.join("/"))
}

/// One that runs, and has its line in what was run.
#[derive(Debug)]
pub struct Typed {
    session: Session,
    log: Log,
    logged: usize,
    wrote: Wrote,
    said: String,
}

impl Session {
    /// `command` writes from now on: the plans that it bears on are old, and it is listed.
    pub fn typed(&self, command: &Command, wrote: Wrote, began: SystemTime) -> Typed {
        let is_whole = matches!(wrote, Wrote::Checkout(_));
        let said = command.said();
        let what = What::Typed { said: said.clone(), is_whole };
        let logged = self.log().begin(what, wrote.place(), By::Terminal, began);
        self.has_written(&wrote);
        Typed { session: self.clone(), log: self.log().clone(), logged, wrote, said }
    }

    fn has_written(&self, wrote: &Wrote) {
        match wrote {
            Wrote::State(place, identity) => self.state_was_written(place, Some(identity)),
            Wrote::Checkout(top) => self.checkout_was_written(top),
        }
    }
}

impl Typed {
    /// The command, without what was given to it.
    pub fn said(&self) -> &str {
        &self.said
    }

    pub fn wrote(&self) -> &Wrote {
        &self.wrote
    }

    /// It has ended, with `code` where that is known. What was planned while it ran is old
    /// too: it writes as it goes.
    pub fn ends(self, code: Option<i32>) {
        self.session.has_written(&self.wrote);
        match code {
            None => self.log.end(self.logged, Went::NotSaid, "ended; nobody knows how"),
            Some(0) => self.log.end(self.logged, Went::Well, "ended"),
            Some(code) => self.log.end(self.logged, Went::Badly, &format!("ended with {code}")),
        }
    }
}

/// A state that was written: the last time.
pub(crate) struct Write {
    pub what: Written,
    pub at: usize,
}

#[derive(PartialEq, Eq)]
pub(crate) enum Written {
    One(Place, Option<Shared>),
    /// Whichever of this checkout, or of one in it or around it.
    Some(PathBuf),
}

impl Written {
    /// The same root and workspace, or the same state by whichever root.
    pub fn is_of(&self, place: &Place, state: Option<&Shared>) -> bool {
        match self {
            Self::One(one, its) => one == place || (its.is_some() && its.as_ref() == state),
            Self::Some(top) => place.checkout.starts_with(top) || top.starts_with(&place.checkout),
        }
    }
}
