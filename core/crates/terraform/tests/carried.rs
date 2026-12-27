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
        carried(&self.top.join(folder), is_whole, None, |folder, words| self.git(folder, words))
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
    let found = carried(&shop.top, true, None, older).unwrap();
    assert!(found.said().contains("1 file there"), "{}", found.said());
    let nothing = |_: &Path, _: &[&str]| None;
    let unsure = carried(&shop.top, true, None, nothing).unwrap();
    assert!(unsure.to_string().starts_with("Git can’t say"), "{unsure}");
}

/// An init unpacks one that is packed, and no link says where it was.
#[test]
fn an_init_takes_from_the_roots_own_plugins() {
    let Some(shop) = Shop::new() else { return };
    shop.has("live/main.tf");
    shop.has("live/terraform.d/plugins/x/provider.zip");
    shop.does(&shop.top, &["add", "--force", "live"]);
    for (folder, is_whole) in [("live", false), ("", true)] {
        assert_eq!(shop.carried(folder, is_whole), None, "nothing starts before an init");
    }
    shop.has("live/.terraform/providers/x/provider");
    for (folder, is_whole) in [("live", false), ("", true)] {
        let said = shop.carried(folder, is_whole).unwrap().to_string();
        assert!(said.contains("1 file in ") && said.contains("terraform.d"), "{said}");
    }
}

/// The system may keep it from us, on Windows.
fn links(to: &Path, at: &Path) -> bool {
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    #[cfg(unix)]
    let made = std::os::unix::fs::symlink(to, at);
    #[cfg(windows)]
    let made = std::os::windows::fs::symlink_dir(to, at);
    made.is_ok()
}

const LEFT: &str = "live/.terraform/providers/registry.terraform.io/acme/thing/1.0.0/any";

#[test]
fn a_link_is_what_it_leads_to() {
    let Some(shop) = Shop::new() else { return };
    shop.has("live/main.tf");
    shop.has("vendor/thing/provider");
    // The person's cache is no repository's.
    let cache = shop.top.parent().unwrap().join("cache");
    std::fs::create_dir(&cache).unwrap();
    if !links(&cache, &shop.top.join(LEFT))
        || !links(&shop.top.join("vendor"), &shop.top.join("by"))
    {
        return eprintln!("not run: no links here");
    }
    shop.does(&shop.top, &["add", "--force", "live/main.tf", "vendor", "by"]);
    assert_eq!((shop.carried("live", false), shop.carried("", true)), (None, None));

    let vendor = shop.top.join("vendor/thing");
    // Straight, and by another link that the repository has.
    for (to, files) in [(vendor, 1), (shop.top.join("by"), 2)] {
        std::fs::remove_file(shop.top.join(LEFT))
            .or_else(|_| std::fs::remove_dir(shop.top.join(LEFT)))
            .unwrap();
        assert!(links(&to, &shop.top.join(LEFT)));
        for found in [shop.carried("live", false), shop.carried("", true)] {
            let found = found.expect("it is the repository's");
            assert_eq!(found.files.len(), files, "{found}");
            assert!(found.to_string().contains("vendor"), "{found}");
        }
    }
    // The whole of it may be a link.
    std::fs::remove_dir_all(shop.top.join("live/.terraform")).unwrap();
    assert!(links(&shop.top.join("vendor"), &shop.top.join("live/.terraform")));
    assert!(shop.carried("live", false).is_some());
}

/// `dev_overrides` in them starts a program without any init.
#[test]
fn the_repository_may_have_terraforms_own_settings() {
    let Some(shop) = Shop::new() else { return };
    shop.has("live/dev.tfrc");
    let by = |settings: &Path| {
        let git = |folder: &Path, words: &[&str]| shop.git(folder, words);
        carried(&shop.top.join("live"), false, Some(settings), git)
    };
    let own = shop.top.parent().unwrap().join("own.tfrc");
    std::fs::write(&own, "").unwrap();
    for settings in [Path::new("dev.tfrc"), &own, Path::new("none.tfrc")] {
        assert_eq!(by(settings), None, "{settings:?}");
    }
    shop.does(&shop.top, &["add", "live"]);
    assert_eq!((by(&own), by(Path::new("none.tfrc"))), (None, None));
    let file: PathBuf = ["shop", "live", "dev.tfrc"].iter().collect();
    for settings in [Path::new("dev.tfrc"), &shop.top.join("live/dev.tfrc")] {
        let said = by(settings).unwrap().to_string();
        let has = format!(
            "Terraform has its own settings from a file of the repository, {}",
            file.display()
        );
        assert!(said.starts_with(&has), "{said}");
    }
}
