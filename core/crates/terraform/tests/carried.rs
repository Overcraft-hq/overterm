//! Providers that a repository brings, as the person's own git lists them.

use std::path::{Path, PathBuf};
use std::process::Command;

use overterm_terraform::carried::{Carried, before_init, carried};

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

    fn says(&self, path: &str, text: &str) {
        self.has(path);
        std::fs::write(self.top.join(path), text).unwrap();
    }

    /// What a plan in `live` would start, with these settings.
    fn by(&self, settings: &Path) -> Option<Carried> {
        let git = |folder: &Path, words: &[&str]| self.git(folder, words);
        carried(&self.top.join("live"), false, Some(settings), git)
    }

    /// And an init there.
    fn init(&self, settings: Option<&Path>) -> Option<Carried> {
        let git = |folder: &Path, words: &[&str]| self.git(folder, words);
        before_init(&self.top.join("live"), settings, git)
    }

    /// Settings of the person's own, outside of the repository.
    fn own(&self, text: &str) -> PathBuf {
        let own = self.top.with_file_name("own.tfrc");
        std::fs::write(&own, text).unwrap();
        own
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
    shop.says("live/dev.tfrc", "");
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

/// Both are of the same files: what a person says yes to, once.
fn same(one: Option<&Carried>, other: Option<&Carried>) -> bool {
    one.map(|it| &it.files) == other.map(|it| &it.files)
}

/// It takes from there what a plan starts then, so that is when a person hears of it.
#[test]
fn an_init_is_asked_about_before_there_was_one() {
    let Some(shop) = Shop::new() else { return };
    shop.has("live/main.tf");
    assert_eq!(shop.init(None), None);
    shop.has("live/terraform.d/plugins/x/provider.zip");
    assert_eq!(shop.init(None), None, "it is the person's own");
    shop.does(&shop.top, &["add", "--force", "live"]);
    let first = shop.init(None).expect("an init takes it from there");
    assert!(first.to_string().contains("1 file in "), "{first}");
    assert_eq!(shop.carried("live", false), None, "a plan starts nothing yet");
    // One yes is for the plan after it, too.
    shop.has("live/.terraform/providers/x/provider");
    assert!(same(shop.carried("live", false).as_ref(), Some(&first)));
    shop.says("live/terraform.d/plugins/x/provider.zip", "another program");
    assert!(!same(shop.init(None).as_ref(), Some(&first)));
}

#[test]
fn plugins_that_are_a_link_are_what_it_leads_to() {
    for link in ["live/terraform.d", "live/terraform.d/plugins", "live/terraform.d/plugins/x"] {
        let Some(shop) = Shop::new() else { return };
        shop.has("live/main.tf");
        shop.has("vendor/plugins/x/provider.zip");
        if !links(&shop.top.join("vendor/plugins"), &shop.top.join(link)) {
            return eprintln!("not run: no links here");
        }
        shop.does(&shop.top, &["add", "--force", "."]);
        assert_eq!((shop.carried("live", false), shop.carried("", true)), (None, None), "{link}");
        let first = shop.init(None).expect(link);
        shop.has("live/.terraform/providers/x/provider");
        assert!(same(shop.carried("live", false).as_ref(), Some(&first)), "{link}");
        assert!(same(shop.carried("", true).as_ref(), Some(&first)), "{link}");
        // The link says nothing of what is behind it.
        shop.says("vendor/plugins/x/provider.zip", "another program");
        for found in [shop.init(None), shop.carried("live", false), shop.carried("", true)] {
            assert!(!same(Some(&found.expect(link)), Some(&first)), "{link}");
        }
    }
}

/// Such a link brings the whole repository with it.
#[test]
fn a_link_to_the_repositorys_top_can_be_told() {
    let Some(shop) = Shop::new() else { return };
    shop.has("live/main.tf");
    shop.has("provider");
    if !links(&shop.top, &shop.top.join(LEFT)) {
        return eprintln!("not run: no links here");
    }
    shop.does(&shop.top, &["add", "--force", "live/main.tf", "provider"]);
    let said = shop.carried("live", false).unwrap().to_string();
    assert!(said.contains("2 files in shop."), "{said}");
}

/// A link among the settings is a file more, and no provider.
#[test]
fn settings_behind_a_link_are_counted_apart() {
    let Some(shop) = Shop::new() else { return };
    shop.has("live/.terraform/x/provider");
    shop.says("dev.tfrc", "");
    #[cfg(unix)]
    let made = std::os::unix::fs::symlink("../dev.tfrc", shop.top.join("live/dev.tfrc"));
    #[cfg(windows)]
    let made = std::os::windows::fs::symlink_file("../dev.tfrc", shop.top.join("live/dev.tfrc"));
    if made.is_err() {
        return eprintln!("not run: no links here");
    }
    shop.does(&shop.top, &["add", "--force", "."]);
    let said = shop.by(Path::new("dev.tfrc")).unwrap().to_string();
    assert!(said.contains("1 file in ") && said.contains("own settings"), "{said}");
}

/// Of the repository's settings and of the person's: the program is the repository's.
#[test]
fn a_program_that_settings_name_is_asked_about_again_once_it_is_another() {
    let Some(shop) = Shop::new() else { return };
    shop.has("live/main.tf");
    shop.has("bin/terraform-provider-thing");
    shop.has("bin/README.md");
    shop.has("elsewhere/none");
    // From where terraform runs, as it takes it.
    let relative = r#"provider_installation { dev_overrides { "acme/thing" = "../bin" } }"#;
    shop.says("live/dev.tfrc", relative);
    let own = shop.own(relative);
    assert_eq!((shop.by(&own), shop.by(Path::new("dev.tfrc"))), (None, None), "the person's own");
    shop.does(&shop.top, &["add", "--force", "."]);
    let before = [shop.by(&own).expect("own"), shop.by(Path::new("dev.tfrc")).expect("theirs")];
    let program: PathBuf = ["shop", "bin", "terraform-provider-thing"].iter().collect();
    for found in &before {
        let has = format!("1 file in {}.", program.display());
        assert!(found.to_string().contains(&has), "{found}");
    }
    assert_eq!((before[0].files.len(), before[1].files.len()), (1, 2));
    assert!(same(shop.init(Some(&own)).as_ref(), Some(&before[0])));

    shop.says("bin/README.md", "other words");
    assert!(same(shop.by(&own).as_ref(), Some(&before[0])), "that is no program");
    shop.says("bin/terraform-provider-thing", "another program");
    assert!(!same(shop.by(&own).as_ref(), Some(&before[0])));
    assert!(!same(shop.by(Path::new("dev.tfrc")).as_ref(), Some(&before[1])));
    for others in ["elsewhere", "nowhere", "bin/README.md"] {
        let own = shop.own(&relative.replace("bin", others));
        assert_eq!(shop.by(&own), None, "{others}");
    }
}

#[test]
fn a_packed_provider_of_a_mirror_is_asked_about_again_once_it_is_another() {
    const PACKED: &str =
        "mirror/registry.terraform.io/acme/thing/terraform-provider-thing_1.0.0_any_any.zip";
    const UNPACKED: &str = "mirror/registry.terraform.io/acme/other/1.0.0/any_any/LICENSE";
    let Some(shop) = Shop::new() else { return };
    shop.has("live/main.tf");
    shop.has("mirror/README.md");
    shop.has(PACKED);
    shop.has(UNPACKED);
    let text = |path: &str| {
        let path = path.replace('\\', "\\\\");
        format!(
            "provider_installation {{\n  filesystem_mirror {{\n    path = \"{path}\"\n    include = [\"acme/*\"]\n  }}\n  direct {{}}\n}}\n"
        )
    };
    let own = shop.own(&text("../mirror"));
    assert_eq!(shop.init(Some(&own)), None, "the person's own");
    shop.does(&shop.top, &["add", "--force", "."]);
    assert_eq!(shop.by(&own), None, "nothing starts before an init");
    let first = shop.init(Some(&own)).expect("an init takes it from there");
    assert!(first.to_string().contains("2 files in "), "{first}");
    shop.has("live/.terraform/providers/x/provider");
    assert!(same(shop.by(&own).as_ref(), Some(&first)));
    let full = shop.own(&text(&shop.top.join("mirror").to_string_lossy()));
    assert!(same(shop.by(&full).as_ref(), Some(&first)));

    shop.says("mirror/README.md", "other words");
    assert!(same(shop.by(&own).as_ref(), Some(&first)), "that is no provider");
    shop.says(PACKED, "another program");
    assert!(!same(shop.by(&own).as_ref(), Some(&first)));
}

#[cfg(unix)]
#[test]
fn a_mirror_elsewhere_may_lead_back_into_the_repository() {
    let Some(shop) = Shop::new() else { return };
    shop.has("live/main.tf");
    shop.has("packed/thing.zip");
    shop.does(&shop.top, &["add", "--force", "."]);
    let elsewhere = tempfile::tempdir().unwrap();
    let of_it = elsewhere.path().join("registry.terraform.io/acme/thing");
    std::fs::create_dir_all(&of_it).unwrap();
    let packed = of_it.join("terraform-provider-thing_1.0.0_any_any.zip");
    std::fs::write(&packed, "x").unwrap();
    let path = elsewhere.path().to_string_lossy().replace('\\', "\\\\");
    let own = format!("provider_installation {{ filesystem_mirror {{ path = \"{path}\" }} }}");
    let own = shop.own(&own);
    assert_eq!(shop.init(Some(&own)), None, "the person's own");
    std::fs::remove_file(&packed).unwrap();
    if links(&shop.top.join("packed/thing.zip"), &packed) {
        assert_eq!(shop.init(Some(&own)).expect("it leads there").files.len(), 1);
    }
}

/// They hold tokens, and nothing of those is in what is found, said or agreed to.
#[test]
fn nothing_of_a_credential_is_kept_of_settings() {
    const SECRET: &str = "acme-hunter2";
    let Some(shop) = Shop::new() else { return };
    shop.has("live/main.tf");
    shop.has("bin/terraform-provider-thing");
    shop.does(&shop.top, &["add", "--force", "."]);
    let token = format!("credentials \"app.terraform.io\" {{ token = \"{SECRET}\" }}\n");
    assert_eq!(shop.by(&shop.own(&token)), None, "it names no program");
    for places in [r#"{ dev_overrides { a = "../bin" } }"#, r#"{ dev_overrides { a = "$BIN" } }"#] {
        let own = shop.own(&format!("{token}provider_installation {places}\n"));
        let found = shop.by(&own).expect("it names one, or may");
        let said = format!("{found:?} {found} {}", found.said());
        assert!(!said.contains(SECRET) && !said.contains("app.terraform.io"), "{said}");
    }
}

/// Nobody can say what they name, and it may be a program of the repository.
#[test]
fn settings_that_are_not_understood_are_asked_about() {
    let Some(shop) = Shop::new() else { return };
    shop.has("live/main.tf");
    shop.does(&shop.top, &["add", "--force", "."]);
    let own = shop.own("plugin_cache_dir = \"/cache\"\n");
    assert_eq!(shop.by(&own), None);
    let odd = "provider_installation { dev_overrides { \"acme/thing\" = \"${BIN}\" } }";
    let own = shop.own(odd);
    let first = shop.by(&own).expect("it may name anything");
    assert!(first.to_string().contains("own.tfrc"), "{first}");
    assert!(same(shop.by(&own).as_ref(), Some(&first)), "a yes is for good");
    let own = shop.own(&format!("{odd} "));
    assert!(!same(shop.by(&own).as_ref(), Some(&first)), "but of this file");
    // The repository's own is so by itself, and by what it may name.
    shop.says("live/dev.tfrc", odd);
    shop.does(&shop.top, &["add", "--force", "."]);
    let said = shop.by(Path::new("dev.tfrc")).unwrap().to_string();
    assert!(said.contains("a file of the repository") && said.contains("can’t be told"), "{said}");
}
