//! What a person means by "the folder" of something deep inside it.

use std::path::{Path, PathBuf};

use crate::watch::Reach;

/// The checkout a folder is in, else itself. The person's own folder is never
/// taken for one, though some keep it in git: everything would be in it.
pub fn checkout_of(directory: &Path, home: Option<&Path>) -> PathBuf {
    let is_home = |folder: &Path| home.is_some_and(|it| it == folder);
    let above = directory.ancestors().take(64).take_while(|it| !is_home(it));
    // A worktree has a file there, a repository a folder.
    let mut above = above.filter(|it| it.parent().is_some());
    let top = above.find(|it| it.join(".git").symlink_metadata().is_ok());
    top.unwrap_or(directory).to_owned()
}

/// The folder to watch for one file, by its real path. None for a file in the
/// home folder itself, or in what that is in: everything a person does happens
/// there.
///
/// `from_top`: that of the whole checkout, when it is in one. For Windows,
/// where no folder above a watched one can be renamed: a file open in a
/// worktree would keep it from moving. Elsewhere that is no matter, and costs
/// (docs/rust.md, The editor).
pub fn watched_from(file: &Path, home: Option<&Path>, from_top: bool) -> Option<(PathBuf, Reach)> {
    let is_the_persons = |folder: &Path| home.is_some_and(|home| home.starts_with(folder));
    let folder = file.parent().filter(|folder| !is_the_persons(folder))?;
    // Not a disk's top either.
    let mut above = folder
        .ancestors()
        .take(if from_top { 64 } else { 0 })
        .take_while(|above| !is_the_persons(above) && above.parent().is_some());
    // A worktree has a file there, a repository a folder.
    let top = above.find(|above| above.join(".git").symlink_metadata().is_ok());
    Some(match top {
        Some(top) => (top.to_owned(), Reach::All),
        None => (folder.to_owned(), Reach::Itself),
    })
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn a_folder_is_in_a_checkout_but_never_in_the_persons_own() {
        let top = tempfile::tempdir().unwrap();
        let home = top.path().join("home");
        for folder in [".git", "code/shop/.git", "code/shop/src/deep", "tree/src", "plain/inner"] {
            fs::create_dir_all(home.join(folder)).unwrap();
        }
        fs::write(home.join("tree/.git"), "gitdir: elsewhere").unwrap();
        for (directory, expected) in [
            ("code/shop/src/deep", "code/shop"),
            ("code/shop", "code/shop"),
            ("tree/src", "tree"),
            ("plain/inner", "plain/inner"),
            ("code", "code"),
            ("", ""),
            ("nowhere/at/all", "nowhere/at/all"),
        ] {
            let found = checkout_of(&home.join(directory), Some(&home));
            assert_eq!(found, home.join(expected), "of {directory}");
        }
        let top = Path::new(if cfg!(windows) { r"C:\" } else { "/" });
        assert_eq!(checkout_of(top, Some(&home)), top);
    }

    #[test]
    fn a_file_is_watched_by_its_folder_or_its_checkouts_top_and_never_by_home() {
        let home = tempfile::tempdir().unwrap();
        let home = home.path().canonicalize().unwrap();
        let (tree, deep) = (home.join("work/tree"), home.join("work/tree/src/deep"));
        fs::create_dir_all(&deep).unwrap();
        fs::write(tree.join(".git"), "gitdir: elsewhere").unwrap();
        fs::create_dir_all(home.join("work/main/.git/worktrees/tree")).unwrap();
        // The dotfiles' own repository makes no checkout of all that is there.
        fs::create_dir(home.join(".git")).unwrap();
        let main = home.join("work/main");
        for (file, itself, top) in [
            ("a", None, None),
            ("work/b", Some(home.join("work")), None),
            ("work/tree/src/deep/d", Some(deep), Some(&tree)),
            ("work/tree/c", Some(tree.clone()), Some(&tree)),
            // What git keeps of a checkout is in the first one of them.
            ("work/main/.git/HEAD", Some(main.join(".git")), Some(&main)),
            (
                "work/main/.git/worktrees/tree/HEAD",
                Some(main.join(".git/worktrees/tree")),
                Some(&main),
            ),
        ] {
            let file = home.join(file);
            let itself = itself.map(|it| (it, Reach::Itself));
            assert_eq!(watched_from(&file, Some(&home), false), itself, "{}", file.display());
            let from_top = top.map(|it| (it.clone(), Reach::All)).or(itself);
            assert_eq!(watched_from(&file, Some(&home), true), from_top, "{}", file.display());
        }
    }
}
