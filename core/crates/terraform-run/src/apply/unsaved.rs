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
use overterm_terraform::state;
use serde::{Deserialize, Serialize};

use super::kept::Kept;
use crate::heard::Told;

const ERRORED: &str = "errored.tfstate";

/// Where the state is. It has every secret that it had in the clear.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Unsaved {
    /// All of it in `errored.tfstate`, in the root's folder.
    File(PathBuf),
    /// All of it in what terraform has said, which is kept here.
    Said(PathBuf),
    /// Nowhere: terraform says so itself.
    Lost,
    /// Terraform may have saved it or not: what it said was cut short, or it said that it
    /// couldn't and the state isn't to be found. With an `errored.tfstate` that isn't whole.
    NotKnown(Option<PathBuf>),
}

/// Where a state belongs.
#[derive(Clone, Copy, Debug)]
pub(super) struct Belongs<'b> {
    pub(super) tool: &'b str,
    /// The root's.
    pub(super) folder: &'b Path,
    pub(super) workspace: &'b str,
}

impl Unsaved {
    /// What an apply that didn't end well has left of its state. `has_failed`: terraform has
    /// ended by itself, and not well. `has_said_other`: it said why beside its stream, before
    /// it had one.
    pub(super) fn find(
        kept: &Kept,
        folder: &Path,
        told: &Told,
        has_failed: bool,
        has_said_other: bool,
    ) -> Option<Self> {
        // Before the file: terraform prints the state where it couldn't write that, and a
        // piece of it may lie there all the same.
        if is_printed(&kept.out()).unwrap_or(false) {
            // Where it can't be put aside it stays where it is.
            return Some(Self::Said(kept.put_aside().unwrap_or_else(|_| kept.out())));
        }
        if told.is_lost {
            return Some(Self::Lost);
        }
        let file = folder.join(ERRORED);
        let lies_there = file.symlink_metadata().is_ok();
        if lies_there && is_whole(&file) {
            return Some(Self::File(file));
        }
        // It never fails without a word. One that is missing may have been about the state.
        let is_silent = !told.has_said_why && (told.has_begun || !has_said_other);
        let is_unsure = has_failed && (told.is_cut || is_silent);
        (told.is_unsaved || lies_there || is_unsure)
            .then(|| Self::NotKnown(lies_there.then_some(file)))
    }

    /// What lies in a root's folder, whoever has left it.
    pub(super) fn in_folder(folder: &Path) -> Option<Self> {
        let file = folder.join(ERRORED);
        file.symlink_metadata().ok()?;
        Some(if is_whole(&file) { Self::File(file) } else { Self::NotKnown(Some(file)) })
    }

    /// What to do about it. The ways are terraform's own.
    pub(super) fn way(&self, belongs: Belongs<'_>) -> String {
        const FORKS: &str = "A plan or an apply before that forks the state.";
        const SECRETS: &str = "Every secret of the state is in there.";
        let (tool, workspace) = (escaped(belongs.tool), escaped(belongs.workspace));
        let folder = belongs.folder.display().to_string();
        let folder = escaped(&folder);
        let select = format!("“{tool} workspace select {workspace}”");
        let push = format!("{select} and then “{tool} state push {ERRORED}”");
        match self {
            Self::File(_) => format!(
                "Terraform couldn't save the state of the workspace {workspace}. It is in \
                 {ERRORED} in {folder}, and nowhere else. Run {push} in that folder, and delete \
                 the file once that went well. {FORKS} {SECRETS}"
            ),
            Self::Said(path) => format!(
                "Terraform couldn't save the state of the workspace {workspace}, nor write it to \
                 a file. It stands in what terraform has said, and nowhere else: in {}, on the \
                 line with “Emergency state dump”. Save what is under “state” there, from the \
                 first {{ to the last }}, as {ERRORED} in {folder}, and run {push} in that \
                 folder. {FORKS} {SECRETS}",
                escaped(&path.display().to_string())
            ),
            Self::Lost => format!(
                "Terraform couldn't save the state of the workspace {workspace} anywhere. What \
                 it has made is there and in no state. Run {select} in {folder}, and import it, \
                 one by one."
            ),
            Self::NotKnown(file) => {
                let file = match file {
                    Some(_) => format!(
                        " There is an {ERRORED} in {folder}, and it isn't a whole state: don't \
                         push it."
                    ),
                    None => format!(" No {ERRORED} was found in {folder}."),
                };
                format!(
                    "Terraform may not have saved the state of the workspace {workspace}: it \
                     says that it couldn't, or what it said was cut short.{file} What it has \
                     made may be in no state. Run {select} and then “{tool} state list” in that \
                     folder, look what is there and not in the list, and import it."
                )
            }
        }
    }
}

fn is_whole(file: &Path) -> bool {
    let is_file = file.metadata().is_ok_and(|about| about.is_file());
    is_file && File::open(file).is_ok_and(state::is_whole)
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
