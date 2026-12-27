//! Whether what an init puts into a folder came with its repository instead. Validate
//! starts the programs that are there: an init of the person's fetched those, but a
//! repository can carry a `.terraform` of its own, with any program in it.

use std::path::Path;

use overterm_git::program::Git;
use overterm_platform::process::{Cancel, Environment, Processes};

/// The repository's own, or nobody can say that they aren't.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Carried {
    /// None: there is a repository, and git doesn't answer.
    pub files: Option<usize>,
    /// What tells them from others that may be there later.
    pub content: String,
}

/// None: there is nothing to start, or an init here put it there. Where there is no
/// repository nobody can have carried it. It waits for git.
pub fn carried(folder: &Path, processes: &Processes, environment: &Environment) -> Option<Carried> {
    if folder.join(".terraform").symlink_metadata().is_err() {
        return None;
    }
    let is_one = |folder: &Path| folder.join(".git").symlink_metadata().is_ok();
    if !folder.ancestors().any(is_one) {
        return None;
    }
    // By whatever name the disk takes for the same: some see no difference between
    // capitals, and Windows none in a dot at the end.
    let words = ["ls-files", "--stage", "-z", "--", ":(icase).terraform*"];
    let git = Git::new(processes, environment);
    let listed = git.and_then(|git| git.run(folder, &words, &Cancel::default()).ok());
    let Some(listed) = listed.filter(|it| !it.cut) else {
        return Some(Carried { files: None, content: String::new() });
    };
    let own: Vec<&str> = listed.text.split('\0').filter(|it| is_inside(it)).collect();
    if own.is_empty() {
        return None;
    }
    // As git has them, and as they are now: somebody may have written over one.
    let as_it_is = |entry: &&str| {
        let name = entry.split_once('\t').map_or("", |it| it.1);
        let about = folder.join(name).symlink_metadata().ok();
        let about = about.map(|it| (it.len(), it.modified().ok()));
        format!("{entry} {about:?}\n")
    };
    Some(Carried { files: Some(own.len()), content: own.iter().map(as_it_is).collect() })
}

/// `100755 3f2a… 0\t.terraform/providers/…`: a file in it, or it itself as a link or
/// another repository.
fn is_inside(entry: &str) -> bool {
    let Some((_, path)) = entry.split_once('\t') else { return false };
    let first = path.split('/').next().unwrap_or(path);
    first.trim_end_matches(['.', ' ']).eq_ignore_ascii_case(".terraform")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_in_that_folder() {
        for path in [
            ".terraform/providers/registry.terraform.io/x/provider",
            ".terraform",
            ".Terraform/a",
            ".TERRAFORM./a",
            ".terraform /a",
        ] {
            assert!(is_inside(&format!("100755 3f2a 0\t{path}")), "{path}");
        }
        for path in [".terraform.lock.hcl", ".terraform-version", ".terraformrc", "a/.terraform/b"]
        {
            assert!(!is_inside(&format!("100644 3f2a 0\t{path}")), "{path}");
        }
        assert!(!is_inside(""));
    }
}
