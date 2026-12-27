//! Providers that a repository brings, as the person's own git lists them.

use std::path::{Path, PathBuf};
use std::process::Command;

use overterm_terraform::carried::{Carried, carried};

struct Shop {
    _folder: tempfile::TempDir,
    top: PathBuf,
}

impl Shop {
    /// `None`: there is no git here.
    fn new() -> Option<Self> {
        let folder = tempfile::tempdir().unwrap();
        let top = folder.path().canonicalize().unwrap().join("shop");
        std::fs::create_dir(&top).unwrap();
        let shop = Self { _folder: folder, top };
        if shop.git(&shop.top, &["init", "--quiet"]).is_none() {
            eprintln!("not run: there is no git");
            return None;
        }
        Some(shop)
    }

    fn git(&self, folder: &Path, words: &[&str]) -> Option<String> {
        let own = ["-c", "user.name=acme", "-c", "user.email=acme@globex.test"];
        let mut git = Command::new("git");
        git.args(own).args(words).current_dir(folder);
        // Nothing of whoever runs this.
        git.env("HOME", self._folder.path());
        git.env("GIT_CONFIG_NOSYSTEM", "1").env("GIT_CONFIG_GLOBAL", "");
        let said = git.output().ok().filter(|it| it.status.success())?;
        Some(String::from_utf8(said.stdout).unwrap())
    }

    fn does(&self, folder: &Path, words: &[&str]) {
        assert!(self.git(folder, words).is_some(), "git {words:?}");
    }

    fn has(&self, path: &str) {
        let path = self.top.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "a program").unwrap();
    }

    fn carried(&self, folder: &str, is_whole: bool) -> Option<Carried> {
        carried(&self.top.join(folder), is_whole, |folder, words| self.git(folder, words))
    }

    /// `mods` is another repository, which this one brings.
    fn has_a_submodule(&self) {
        let mods = self.top.join("mods");
        self.has("mods/live/.terraform/providers/x/provider");
        self.does(&mods, &["init", "--quiet"]);
        self.does(&mods, &["add", "--force", "."]);
        self.does(&mods, &["commit", "--quiet", "--no-gpg-sign", "--message", "all"]);
        // It is there already: nothing is fetched.
        let from = "https://example.invalid/mods";
        self.does(&self.top, &["submodule", "--quiet", "add", from, "mods"]);
    }
}

#[test]
fn what_an_init_fetched_is_nobodys_but_the_persons() {
    let Some(shop) = Shop::new() else { return };
    shop.has("live/.terraform/x/provider");
    assert_eq!((shop.carried("live", false), shop.carried("", true)), (None, None));
    shop.does(&shop.top, &["add", "--force", "live"]);
    for found in [shop.carried("live", false), shop.carried("", true)] {
        assert_eq!(found.unwrap().files.len(), 1);
    }
}

#[test]
fn a_submodules_own_came_with_the_repository_too() {
    let Some(shop) = Shop::new() else { return };
    shop.has_a_submodule();
    let found = shop.carried("", true).expect("terraform-ls starts them as well");
    let place: PathBuf = ["shop", "mods", "live", ".terraform"].iter().collect();
    let said = format!("in {}, and 1 file there is the repository’s own", place.display());
    assert_eq!(found.said(), said);
    // Whoever works in it is told the same.
    assert_eq!(shop.carried("mods/live", false).unwrap().files, found.files);
}

/// It knows `--recurse-submodules` for names alone.
#[test]
fn an_older_git_finds_them_too() {
    let Some(shop) = Shop::new() else { return };
    shop.has_a_submodule();
    let older = |folder: &Path, words: &[&str]| {
        if words.contains(&"--stage") { None } else { shop.git(folder, words) }
    };
    let found = carried(&shop.top, true, older).unwrap();
    assert!(found.said().contains("1 file there"), "{}", found.said());
    let nothing = |_: &Path, _: &[&str]| None;
    let unsure = carried(&shop.top, true, nothing).unwrap();
    assert!(unsure.to_string().starts_with("Git can’t say"), "{unsure}");
}
