//! What a person means by "the folder" of something deep inside it.

use std::path::{Path, PathBuf};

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
}
