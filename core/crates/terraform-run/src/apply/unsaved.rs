//! A state that terraform couldn't save. It is the only thing that knows of what an apply has
//! made, and may lie in one place that a person has to be told of, or in none.
//!
//! **What isn't sure is said to be so, and never left out**: a disk that is full keeps
//! terraform from writing the state, the file in its place, and the words that tell of both.
//! Until the person says that it is saved, nothing is applied at that state, from whichever
//! folder and by whichever Overterm.
//!
//! What terraform does, by its source (internal/backend/local/backend_apply.go of 1.17.3): it
//! writes `errored.tfstate` in the folder it runs in. Where it can't, it prints the state on
//! one line. After either it says that it couldn't save it, all of that at its very end.

use std::fs::File;
use std::io::{self, BufRead as _, BufReader};
use std::path::{Path, PathBuf};

use overterm_terraform::said::escaped;
use overterm_terraform::state::{self, Head};
use serde::{Deserialize, Serialize};

use super::kept::Kept;
use crate::heard::Told;
use crate::long::real;

const ERRORED: &str = "errored.tfstate";

/// Where the state is. It has every secret that it had in the clear.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Unsaved {
    /// All of it in `errored.tfstate`, in the root's folder.
    File(PathBuf, Head),
    /// All of it in what terraform has said, which is kept here.
    Said(PathBuf),
    /// Nowhere: terraform says so itself.
    Lost,
    /// A whole one lies in the folder, and nobody can say that it is this apply's.
    Unclaimed(PathBuf, Head),
    /// Terraform may have saved it or not: what it said was cut short, or it said that it
    /// couldn't and the state isn't to be found. With an `errored.tfstate` that isn't whole.
    NotKnown(Option<PathBuf>),
}

/// How an apply has ended, for what it doesn't say of its state.
#[derive(Clone, Copy, Debug)]
pub(super) struct Ended {
    /// It may have failed to save it: it has ended with an error, or nobody knows how.
    pub(super) may_have_failed: bool,
    /// Not even whether it had come to its end.
    pub(super) is_end_unknown: bool,
    /// It said why beside its stream, before it had one.
    pub(super) has_said_other: bool,
    /// No other apply was in the folder, whose state the file may be.
    pub(super) was_alone: bool,
}

/// Where a state belongs.
#[derive(Clone, Copy, Debug)]
pub(super) struct Belongs<'b> {
    pub(super) tool: &'b str,
    /// The root's.
    pub(super) folder: &'b Path,
    pub(super) workspace: &'b str,
    /// Whether its backend has any: one without refuses to select even `default`.
    pub(super) has_workspaces: bool,
    /// The file that is the state, where it is one of this computer's.
    pub(super) state_file: Option<&'b str>,
}

impl Unsaved {
    /// What an apply that didn't end well has left of its state.
    pub(super) fn find(kept: &Kept, folder: &Path, told: &Told, ended: Ended) -> Option<Self> {
        // Before the file: terraform prints the state where it couldn't write that, and a
        // piece of it may lie there all the same.
        if is_printed(&kept.out()).unwrap_or(false) {
            // Where it can't be put aside it stays where it is, and is tried again.
            return Some(Self::Said(kept.put_aside().unwrap_or_else(|_| kept.out())));
        }
        if told.is_lost {
            return Some(Self::Lost);
        }
        // It never fails without a word. One that is missing may have been about the state.
        // Its last words are what it did, once the state was saved: where nobody knows how it
        // ended and those aren't there, that may be missing too.
        let is_silent = !told.has_said_why && (told.has_begun || !ended.has_said_other);
        let is_cut = told.is_cut || is_silent || ended.is_end_unknown;
        let has_said_all = told.counts.is_some();
        let is_unsure = ended.may_have_failed && !has_said_all && is_cut;
        if !told.is_unsaved && !is_unsure {
            // What lies there is somebody else's, and stops the next apply.
            return None;
        }
        Some(match Lying::in_folder(folder) {
            None => Self::NotKnown(None),
            Some(Lying { path, head: None }) => Self::NotKnown(Some(path)),
            Some(Lying { path, head: Some(head) }) if told.is_unsaved && ended.was_alone => {
                Self::File(path, head)
            }
            Some(Lying { path, head: Some(head) }) => Self::Unclaimed(path, head),
        })
    }

    /// Whether it is what lies there.
    pub(super) fn names(&self, lying: &Lying) -> bool {
        let is_there = |path: &Path| real(path.to_owned()) == real(lying.path.clone());
        matches!(self, Self::File(path, head)
            if Some(head) == lying.head.as_ref() && is_there(path))
    }

    /// What to do about it. The ways are terraform's own.
    pub(super) fn way(&self, belongs: Belongs<'_>) -> String {
        const FORKS: &str = "A plan or an apply before that forks the state.";
        const SECRETS: &str = "Every secret of the state is in there.";
        let (tool, workspace) = (escaped(belongs.tool), escaped(belongs.workspace));
        let folder = belongs.folder.display().to_string();
        let folder = escaped(&folder);
        // Another may be selected by now, and an empty one takes any state.
        let select = match belongs.has_workspaces {
            true => format!("“{tool} workspace select {workspace}” and then "),
            false => String::new(),
        };
        let push = format!("{select}“{tool} state push {ERRORED}”");
        // The disk that had no room for the one had none for the other.
        let is_cut = belongs.state_file.map(escaped).map(|file| {
            format!(
                " If {tool} can't read the state that is there, {file} was cut short too: move \
                 it aside first, and delete nothing."
            )
        });
        let is_cut = is_cut.unwrap_or_default();
        match self {
            Self::File(..) => format!(
                "Terraform couldn't save the state of the workspace {workspace}. It is in \
                 {ERRORED} in {folder}, and nowhere else. Run {push} in that folder, and delete \
                 the file once that went well.{is_cut} {FORKS} {SECRETS}"
            ),
            Self::Said(path) => format!(
                "Terraform couldn't save the state of the workspace {workspace}, nor write it to \
                 a file. It stands in what terraform has said, and nowhere else: in {}, on the \
                 line with “Emergency state dump”. Save what is under “state” there, from the \
                 first {{ to the last }}, as {ERRORED} in {folder}, and run {push} in that \
                 folder.{is_cut} {FORKS} {SECRETS}",
                escaped(&path.display().to_string())
            ),
            Self::Unclaimed(_, head) => {
                format!("{} {}", nobodys(folder.as_ref(), Some(head)), SECRETS)
            }
            Self::Lost => format!(
                "Terraform couldn't save the state of the workspace {workspace} anywhere. What \
                 it has made is there and in no state. Run {select}“{tool} import” in {folder}, for \
                 each."
            ),
            Self::NotKnown(file) => {
                let file = match file {
                    Some(_) => format!(
                        " There is an {ERRORED} in {folder}, and it is broken, not a whole state: \
                         don't push it, and don't delete it before all of this is settled."
                    ),
                    None => format!(" No {ERRORED} was found in {folder}."),
                };
                let before = belongs
                    .state_file
                    .map(escaped)
                    .map(|file| format!(" What it was before the apply may be in {file}.backup."));
                let before = before.unwrap_or_default();
                format!(
                    "Terraform may not have saved the state of the workspace {workspace}: it \
                     says that it couldn't, or what it said was cut short.{file} What it has \
                     made may be in no state. Run {select}“{tool} state list” in that folder, \
                     look what is there and not in the list, and import it.{is_cut}{before}"
                )
            }
        }
    }
}

/// An `errored.tfstate`, whoever has left it.
pub(super) struct Lying {
    pub(super) path: PathBuf,
    /// `None` where it isn't a whole state.
    head: Option<Head>,
}

impl Lying {
    pub(super) fn in_folder(folder: &Path) -> Option<Self> {
        let path = folder.join(ERRORED);
        path.symlink_metadata().ok()?;
        let is_file = path.metadata().is_ok_and(|about| about.is_file());
        let head = is_file.then(|| File::open(&path).ok().and_then(Head::read)).flatten();
        Some(Self { path, head })
    }

    /// What is said of it where no apply has claimed it. **It names no workspace and gives no
    /// command**: the one that is selected may be another than it belongs to.
    pub(super) fn said(&self) -> String {
        let folder = self.path.parent().unwrap_or(&self.path).display().to_string();
        nobodys(&escaped(&folder), self.head.as_ref())
    }
}

fn nobodys(folder: &str, head: Option<&Head>) -> String {
    let rest = "Which workspace it belongs to Overterm doesn't know: not necessarily the one that \
                is selected now.";
    match head {
        Some(head) => format!(
            "A state that terraform couldn't save lies in {folder}: {ERRORED}, {head}. {rest} It \
             belongs where the state has that lineage. An empty workspace would take it too, and \
             its next plan would manage or destroy what isn't its own. Push it where it belongs \
             and delete the file. A plan or an apply before that forks the state."
        ),
        None => format!(
            "An {ERRORED} lies in {folder} that is broken, not a whole state: don't push it. \
             Terraform couldn't save a state there, so what it has made may be in none. {rest} \
             Compare that workspace's state with what is there and import what is missing. \
             Delete the file only after that."
        ),
    }
}

/// Whether all of a state stands on a line of what terraform has said.
fn is_printed(said: &Path) -> io::Result<bool> {
    let mut said = BufReader::new(File::open(said)?);
    let mut line = Vec::new();
    while said.read_until(b'\n', &mut line)? > 0 {
        if state::is_printed(&line) == Some(true) {
            return Ok(true);
        }
        line.clear();
    }
    Ok(false)
}
