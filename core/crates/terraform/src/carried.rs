//! Whether what an init puts into a folder came with its repository instead. Validate, a
//! plan and terraform-ls start the programs that are there: an init of the person's fetched
//! those, but a repository can carry a `.terraform` of its own, with any program in it.

use std::collections::{BTreeSet, HashSet};
use std::fmt;
use std::path::{Path, PathBuf};

use crate::said::escaped;

/// So many places are named.
const NAMED: usize = 3;

/// The repository's own, or nobody can say that they aren't.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Carried {
    /// Each file, with what tells it from another in its place. What a person says yes
    /// to is these.
    pub files: BTreeSet<String>,
    /// There is a repository, and git doesn't answer.
    is_unsure: bool,
    /// The folders they are in: `live/.terraform`.
    places: BTreeSet<String>,
}

impl Carried {
    /// Whether the person said yes to all of them.
    pub fn is_among(&self, agreed: &HashSet<String>) -> bool {
        self.files.iter().all(|it| agreed.contains(it))
    }

    /// In a question that has said already what they are.
    pub fn said(&self) -> String {
        if self.is_unsure {
            return "and git can’t say whether they are the repository’s own".into();
        }
        let whose = match self.files.len() {
            1 => "1 file there is the repository’s own".to_owned(),
            count => format!("{count} files there are the repository’s own"),
        };
        format!("in {}, and {whose}", self.named())
    }

    fn named(&self) -> String {
        let named: Vec<&str> = self.places.iter().map(String::as_str).take(NAMED).collect();
        let more = match self.places.len().saturating_sub(NAMED) {
            0 => String::new(),
            more => format!(" and {more} more"),
        };
        format!("{}{more}", named.join(", "))
    }
}

/// A sentence of its own, in a question about something that starts them.
impl fmt::Display for Carried {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        if self.is_unsure {
            let words =
                "Git can’t say whether the providers in .terraform came with the repository";
            return write!(out, "{words}: they may be any program.");
        }
        let files = match self.files.len() {
            1 => "1 file".to_owned(),
            count => format!("{count} files"),
        };
        write!(
            out,
            "It starts providers that came with the repository, not by an init: {files} in {}. \
             They may be any program.",
            self.named()
        )
    }
}

/// Of a folder alone, which is all that a plan or a validate starts something of, or of a
/// checkout with every folder in it, as terraform-ls does. None: there is nothing to
/// start, or an init here put it there; where there is no repository nobody can have
/// carried it.
///
/// `git` answers what is asked of it in a folder, or `None` where it doesn't, or not with
/// all of it. It waits for that. No variable that changes what a path means to git may
/// reach it.
pub fn carried(
    folder: &Path,
    is_whole: bool,
    git: impl Fn(&Path, &[&str]) -> Option<String>,
) -> Option<Carried> {
    if !is_whole && folder.join(".terraform").symlink_metadata().is_err() {
        return None;
    }
    // One name for each file, whichever way was gone to it.
    let folder = folder.canonicalize().ok()?;
    let is_one = |folder: &Path| folder.join(".git").symlink_metadata().is_ok();
    if !folder.ancestors().any(is_one) {
        return None;
    }
    // By whatever name the disk takes for the same: some see no difference between
    // capitals, and Windows none in a dot at the end. A submodule comes with the
    // repository too.
    let name = if is_whole { ":(icase)*.terraform*" } else { ":(icase).terraform*" };
    let staged = ["ls-files", "--recurse-submodules", "--stage", "-z", "--", name];
    let listed = git(&folder, &staged).map(|it| entries(&it, true));
    // A git before 2.36 has no `--stage` for submodules.
    let names = ["ls-files", "--recurse-submodules", "-z", "--", name];
    let listed = listed.or_else(|| git(&folder, &names).map(|it| entries(&it, false)));
    let Some(listed) = listed else {
        let files = [format!("{} can't be told", folder.display())].into();
        return Some(Carried { files, is_unsure: true, places: BTreeSet::new() });
    };
    let (mut files, mut places) = (BTreeSet::new(), BTreeSet::new());
    for (of_git, path) in listed {
        let Some(inside) = inside(&path) else { continue };
        let file = folder.join(&path);
        // One that isn't on the disk starts nothing.
        let Ok(about) = file.symlink_metadata() else { continue };
        // As git has it, and as it is now: somebody may have written over it.
        let now = (about.len(), about.modified().ok());
        files.insert(format!("{} {of_git} {now:?}", file.display()));
        // Git's separators aren't Windows' own.
        let mut place = PathBuf::from(folder.file_name().unwrap_or_default());
        place.extend(inside.split('/'));
        places.insert(escaped(&place.to_string_lossy()).into_owned());
    }
    (!files.is_empty()).then_some(Carried { files, is_unsure: false, places })
}

/// What git has of each file, where it says so, and its path.
fn entries(listed: &str, is_staged: bool) -> Vec<(String, String)> {
    let entries = listed.split('\0').filter(|it| !it.is_empty());
    let read = |entry: &str| {
        let (of_git, path) = if is_staged { entry.split_once('\t')? } else { ("", entry) };
        Some((of_git.to_owned(), path.to_owned()))
    };
    entries.filter_map(read).collect()
}

/// The part of a path up to its `.terraform`: a folder, or a link or another repository
/// in its place.
fn inside(path: &str) -> Option<&str> {
    let mut end = 0;
    for part in path.split('/') {
        end += part.len();
        if part.trim_end_matches(['.', ' ']).eq_ignore_ascii_case(".terraform") {
            return Some(&path[..end]);
        }
        end += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_in_that_folder() {
        for (path, place) in [
            (".terraform/providers/registry.terraform.io/x/provider", ".terraform"),
            (".terraform", ".terraform"),
            (".Terraform/a", ".Terraform"),
            (".TERRAFORM./a", ".TERRAFORM."),
            (".terraform /a", ".terraform "),
            ("envs/live/.terraform/a/.terraform/b", "envs/live/.terraform"),
        ] {
            assert_eq!(inside(path), Some(place));
        }
        let others =
            [".terraform.lock.hcl", ".terraform-version", "a/.terraformrc", "a/terraform/b", ""];
        assert_eq!(others.map(inside), [None; 5]);
    }

    #[test]
    fn as_a_question_has_it() {
        let of = |files: usize, places: &[&str]| Carried {
            files: (0..files).map(|it| it.to_string()).collect(),
            is_unsure: false,
            places: places.iter().map(|it| (*it).to_owned()).collect(),
        };
        let one = of(1, &["live/.terraform"]).said();
        assert_eq!(one, "in live/.terraform, and 1 file there is the repository’s own");
        let many = of(9, &["a", "b", "c", "d", "e"]).said();
        assert_eq!(many, "in a, b, c and 2 more, and 9 files there are the repository’s own");
    }
}
