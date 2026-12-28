//! Where a pane finds the `overterm` command: the bundle's own `Contents/Helpers`, first on
//! the `PATH` of Overterm's panes and of nobody else's. Nothing is installed anywhere.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use overterm_platform::Platform;

const COMMAND: &str = "overterm";

/// What a pane's environment gets for it. None where the app isn't in a bundle, or the
/// bundle hasn't the command.
pub fn path(platform: &Platform) -> Option<(String, String)> {
    let folder = folder(&std::env::current_exe().ok()?)?;
    let path = in_front(&folder, platform.environment().get("PATH"))?;
    // One that is no text stays as it is: a pane without the command is better than one
    // that finds no program.
    Some(("PATH".into(), path.into_string().ok()?))
}

/// Of the bundle that `program` is in.
fn folder(program: &Path) -> Option<PathBuf> {
    let own = program.parent().filter(|it| it.ends_with("Contents/MacOS"))?;
    let folder = own.with_file_name("Helpers");
    folder.join(COMMAND).is_file().then_some(folder)
}

/// `folder`, once, and then what `path` has. None where its name can't stand in one.
fn in_front(folder: &Path, path: Option<&OsStr>) -> Option<OsString> {
    let rest = path.into_iter().flat_map(std::env::split_paths);
    let rest = rest.filter(|it| it != folder && !it.as_os_str().is_empty());
    std::env::join_paths(std::iter::once(folder.to_owned()).chain(rest)).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_bundle_that_has_it_gives_a_folder() {
        let root = tempfile::tempdir().unwrap();
        let contents = root.path().join("Overterm.app/Contents");
        let (own, helpers) = (contents.join("MacOS"), contents.join("Helpers"));
        std::fs::create_dir_all(&own).unwrap();
        std::fs::create_dir_all(&helpers).unwrap();
        assert_eq!(folder(&own.join("overterm-app")), None);
        std::fs::write(helpers.join(COMMAND), "").unwrap();
        assert_eq!(folder(&own.join("overterm-app")), Some(helpers));
        // As it is built, and as a test runs.
        assert_eq!(folder(&root.path().join("target/debug/overterm-app")), None);
        assert_eq!(path(&crate::isolated().platform), None);
    }

    #[test]
    fn it_stands_first_and_once() {
        let folder = Path::new("/a/Helpers");
        let of = |path: &[&str]| std::env::join_paths(path).unwrap();
        let before = of(&["/usr/bin", "/a/Helpers", "/bin"]);
        let after = in_front(folder, Some(&before)).unwrap();
        assert_eq!(after, of(&["/a/Helpers", "/usr/bin", "/bin"]));
        assert_eq!(in_front(folder, None).unwrap(), "/a/Helpers");
    }

    /// A folder whose name has the sign that stands between two.
    #[cfg(unix)]
    #[test]
    fn a_name_that_cant_stand_in_it_changes_nothing() {
        assert_eq!(in_front(Path::new("/a:b/Helpers"), Some(OsStr::new("/bin"))), None);
    }
}
