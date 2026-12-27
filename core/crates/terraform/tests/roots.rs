//! Roots, modules and the scan of a checkout, in folders of the test's own.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;

use overterm_terraform::config::Config;
use overterm_terraform::disk::{Checkout, NotOurs, Workspace, contents_at, is_workspace, root_at};
use overterm_terraform::risks::Risk;
use overterm_terraform::roots::{
    self, Folder, Kind, LIST, Listing, callers, calls, guess, is_taken_by_itself, is_terraforms,
    is_terragrunts, is_unit, local, nearest, touched,
};
use overterm_terraform::version::{OpenTofu, Pin};
use tempfile::TempDir;

const S3: &str = "terraform {\n  backend \"s3\" {\n    bucket = \"acme-tfstate\"\n  }\n}\n";

/// A repository with these files, and somebody's home that it isn't in.
struct Made {
    folder: TempDir,
}

impl Made {
    fn new(files: &[(&str, &str)]) -> Self {
        let made = Self { folder: tempfile::tempdir().unwrap() };
        fs::create_dir_all(made.path("home")).unwrap();
        fs::create_dir_all(made.path("repo/.git")).unwrap();
        for (path, text) in files {
            made.write(&format!("repo/{path}"), text);
        }
        made
    }

    fn path(&self, path: &str) -> PathBuf {
        self.folder.path().join(path)
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.path(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn open(&self) -> Checkout {
        Checkout::open(&self.path("repo"), &self.path("home")).expect("it is a checkout")
    }
}

fn kinds(folders: &[Folder]) -> BTreeMap<&str, Kind> {
    folders.iter().map(|folder| (&*folder.path, folder.kind)).collect()
}

#[test]
fn git_is_asked_for_what_is_terraforms() {
    assert_eq!(LIST[5], "--", "after it only patterns");
    let ours = ["main.tf", "a.tofu.json", "x.auto.tfvars", "terragrunt.hcl", "root.hcl"];
    for name in ours.into_iter().chain([".terraform.lock.hcl", "net.tftest.hcl"]) {
        assert!(is_terraforms(name), "{name}");
    }
    for name in ["ls-files", "--", "README.md", "variables.hcl", "terraform.tfstate"] {
        assert!(!is_terraforms(name), "{name}");
    }
}

#[test]
fn folders_are_told_apart() {
    let calls = "module \"net\" {\n  source = \"../../modules/acme-net\"\n}\n\
                 module \"tags\" {\n  source = \"../../shared/tags\"\n}\n";
    let made = Made::new(&[
        ("envs/dev/main.tf", calls),
        ("envs/dev/dev.tfvars", ""),
        ("envs/dev/terraform.tfvars", ""),
        ("envs/prod/main.tf", S3),
        ("envs/prod/.terraform.lock.hcl", ""),
        ("envs/dev/tests/a.tftest.hcl", ""),
        ("envs/dev/.terraform/modules/net/main.tf", ""),
        ("modules/acme-net/main.tf", ""),
        // Whatever a folder is called, one with a backend is a root.
        ("modules/state/main.tf", S3),
        ("shared/tags/main.tf", ""),
        ("examples/basic/main.tf", ""),
        ("x/.terragrunt-cache/a/main.tf", ""),
        ("node_modules/a/main.tf", ""),
        ("root.hcl", ""),
        ("live/acme/net/terragrunt.hcl", "terraform {\n  source = \"${get_repo_root()}//m\"\n}\n"),
        ("live/acme/terragrunt.hcl", "# terraform has no source here\n"),
        ("docs/README.md", ""),
    ]);
    let checkout = made.open();
    let listing = checkout.walk().unwrap();
    assert!(!listing.is_cut);
    let folders = guess(&listing, &checkout.read(&listing));
    let expected = BTreeMap::from([
        ("", Kind::Settings),
        ("envs/dev", Kind::Root),
        ("envs/prod", Kind::Root),
        ("examples/basic", Kind::Example),
        ("live/acme", Kind::Settings),
        ("live/acme/net", Kind::Unit),
        ("modules/acme-net", Kind::Module),
        ("modules/state", Kind::Root),
        ("shared/tags", Kind::Module),
    ]);
    assert_eq!(kinds(&folders), expected);

    let at = |path| folders.iter().find(|folder| folder.path == path).unwrap();
    let dev = at("envs/dev");
    assert!(dev.values().eq(["dev.tfvars", "terraform.tfvars"]));
    assert!(dev.values().filter(|file| is_taken_by_itself(file)).eq(["terraform.tfvars"]));
    assert!(!dev.has_lock() && at("envs/prod").has_lock());

    // Git says the same, whatever order it is in, and a conflict more than once.
    let mut paths: Vec<String> = Vec::new();
    for (folder, files) in &listing.folders {
        paths.extend(files.iter().map(|file| match &**folder {
            "" => file.clone(),
            folder => format!("{folder}/{file}"),
        }));
    }
    paths.reverse();
    let answer = [paths.clone(), paths].concat().join("\0") + "\0";
    assert_eq!(Listing::read(answer.as_bytes()), listing);
}

#[test]
fn a_unit_has_a_source_of_its_own() {
    assert!(is_unit("terraform {\n  source = \"../../modules/net\"\n}\n"));
    assert!(!is_unit("include \"root\" {\n  path = find_in_parent_folders()\n}\n"));
    assert!(!is_unit("# terraform { source = \"x\" }\n"));
    assert!(!is_unit("terraform {\n  extra_arguments \"x\" {\n    source = \"y\"\n  }\n}\n"));
}

#[test]
fn terragrunt_is_at_work_by_its_files() {
    let is_its = |files: &[(&str, &str)]| {
        let made = Made::new(files);
        let paths = files.iter().map(|(path, _)| *path);
        let listing = Listing::of(paths, false);
        is_terragrunts(&guess(&listing, &made.open().read(&listing)))
    };
    assert!(is_its(&[("live/root.hcl", ""), ("a/main.tf", "")]));
    assert!(is_its(&[("terragrunt.hcl", "")]));
    assert!(!is_its(&[("live/net/terragrunt.hcl", ""), ("a/main.tf", "")]));
    assert!(!is_its(&[("live/main.tf", "")]));
}

#[test]
fn the_values_that_every_run_takes() {
    let made = Made::new(&[
        ("a/main.tf", ""),
        ("a/terraform.tfvars", ""),
        ("a/b.auto.tfvars", ""),
        ("a/a.auto.tfvars.json", "{}"),
        ("a/prod.tfvars", ""),
        ("a/notes.txt", ""),
    ]);
    let root = made.open().root("a").unwrap();
    assert_eq!(root.var_files, ["a.auto.tfvars.json", "b.auto.tfvars", "terraform.tfvars"]);
}

#[test]
fn what_a_change_reaches() {
    let module = |source: &str| {
        let text = format!("module \"m\" {{\n  source = \"{source}\"\n}}\n");
        Config::read([("main.tf", text.as_bytes())])
    };
    let read = roots::Read {
        configs: BTreeMap::from([
            ("envs/dev".into(), module("../../modules/net")),
            ("envs/live".into(), module("../../modules/net")),
            ("modules/net".into(), module("./subnet")),
            ("modules/net/subnet".into(), module("../../net")),
            ("other".into(), module("hashicorp/consul/aws")),
        ]),
        // What `init` put there, where a source has to be worked out.
        installed: BTreeMap::from([(
            "other".into(),
            vec!["modules/own".into(), ".terraform/modules/x".into()],
        )]),
        ..roots::Read::default()
    };
    let roots = BTreeSet::from(["envs/dev", "envs/live", "other"]);
    let calls = calls(&read);
    let callers = callers(roots.iter().copied(), &calls);
    let both = BTreeSet::from(["envs/dev", "envs/live"]);
    assert_eq!(callers["modules/net"], both);
    assert_eq!(callers["modules/net/subnet"], both, "through another, and round in a circle");
    assert_eq!(callers["other/modules/own"], BTreeSet::from(["other"]));
    assert_eq!(callers.len(), 3);

    let touched = |path| touched([path], &roots, &callers);
    assert_eq!(touched("modules/net/subnet/main.tf"), both);
    assert_eq!(touched("modules/net/policies/a.json"), both);
    assert_eq!(touched("envs/dev/files/a.tpl"), BTreeSet::from(["envs/dev"]));
    assert_eq!(touched("other/modules/own/main.tf"), BTreeSet::from(["other"]));
    assert_eq!(touched("modules/network/main.tf"), BTreeSet::new(), "only begins like one");
    assert_eq!(touched("README.md"), BTreeSet::new());
    assert_eq!(nearest("a/b", &BTreeSet::from([""])), Some(""));
}

#[test]
fn a_source_is_a_folder_only_where_it_is_a_path() {
    assert_eq!(local("../../modules/net", "envs/dev").as_deref(), Some("modules/net"));
    assert_eq!(local("./net", "envs/dev").as_deref(), Some("envs/dev/net"));
    assert_eq!(local("./", "").as_deref(), Some(""));
    for elsewhere in ["../../../x", "hashicorp/consul/aws", "git::https://acme.test/x.git", "/x"] {
        assert_eq!(local(elsewhere, "envs/dev"), None, "{elsewhere}");
    }
}

#[test]
fn a_listing_says_when_it_is_cut() {
    let many = |folders: usize, files: usize| {
        let mut paths = String::new();
        for folder in 0..folders {
            (0..files).for_each(|file| paths.push_str(&format!("f{folder}/{file}.tf\0")));
        }
        Listing::read(paths.as_bytes())
    };
    let folders = many(2_005, 1);
    assert!(folders.is_cut);
    assert_eq!(folders.folders.len(), 2_000);
    let files = many(3, 9_000);
    assert!(files.is_cut);
    assert_eq!(files.folders.values().map(Vec::len).sum::<usize>(), 20_000);
    assert!(!many(3, 3).is_cut);
    assert!(Listing::read(b"a/main.tf\0b/\xFF.tf\0").is_cut, "a name that is no text");
}

#[test]
fn a_root_as_it_is_on_the_disk() {
    let made = Made::new(&[
        ("envs/dev/main.tf", "terraform {\n  required_version = \"~> 1.9\"\n}\n"),
        ("envs/dev/.terraform/environment", "acme-stage\r\n"),
        ("envs/dev/terraform.tfstate.d/acme-stage/terraform.tfstate", "not read"),
        ("envs/dev/terraform.tfstate.d/other/x", ""),
        ("envs/dev/terraform.tfstate.d/notes", "no workspace"),
        (".tool-versions", "terraform 1.9.8\n"),
        ("mise.toml", "[tools]\nterraform = \"1.8\"\n"),
    ]);
    made.write(".terraform-version", "1.0.0\n");
    let checkout = made.open();
    let root = checkout.root("envs/dev").unwrap();
    assert_eq!(root.workspace, Workspace::Named("acme-stage".into()));
    assert_eq!(root.local_workspaces, ["acme-stage", "other"]);
    assert_eq!(root.has_local_state, Some(true));
    assert_eq!(root.backend().unwrap().kind, "local");
    assert_eq!(root.wanted.required.as_deref(), Some("~> 1.9"));
    let pin = Pin { version: "1.9.8".into(), file: ".tool-versions" };
    assert_eq!(root.wanted.pin, Some(pin));
    assert!(root.tofu.is_none() && !root.lacks_init && root.unread.is_empty());

    assert_eq!(checkout.root("envs").unwrap().has_local_state, Some(false));
    for outside in ["../home", "envs/nothing", "mise.toml"] {
        assert!(checkout.root(outside).is_none(), "{outside}");
    }
    // Nothing above the checkout counts.
    fs::remove_file(made.path("repo/.tool-versions")).unwrap();
    fs::remove_file(made.path("repo/mise.toml")).unwrap();
    assert_eq!(checkout.root("envs/dev").unwrap().wanted.pin, None);
}

#[test]
fn what_init_left_is_what_counts() {
    let written = r#"{"backend":{"type":"gcs","config":{"bucket":"acme"}}}"#;
    let required =
        "terraform {\n  required_providers {\n    aws = \"~> 5.0\"\n    tls = \"4\"\n  }\n}\n";
    let lock = "provider \"registry.terraform.io/hashicorp/aws\" {\n  version = \"5.80.0\"\n}\n";
    let made = Made::new(&[
        ("a/main.tf", S3),
        ("a/.terraform/terraform.tfstate", written),
        ("a/.terraform/modules/modules.json", r#"{"Modules":[{"Key":"net","Dir":"../net"}]}"#),
        ("b/main.tf", required),
        ("c/main.tf", required),
        ("c/.terraform.lock.hcl", lock),
        ("d/main.tf", S3),
        ("d/.terraform/terraform.tfstate", "{"),
        ("d/.terraform/environment", "../../../etc"),
    ]);
    let checkout = made.open();
    let root = |path| checkout.root(path).unwrap();
    let a = root("a");
    assert_eq!(a.backend().unwrap().kind, "gcs");
    assert!(a.has_changed_since_init());
    assert_eq!(a.installed[0].folder, "../net");
    assert_eq!(a.has_local_state, None);
    let b = root("b");
    assert!(b.lacks_init && b.unlocked.is_empty() && b.locked.is_none());
    let c = root("c");
    assert_eq!((c.lacks_init, c.unlocked), (false, vec!["tls".to_owned()]));
    // What can't be read is not what isn't there.
    let d = root("d");
    assert_eq!(d.unread, [".terraform/terraform.tfstate"]);
    assert_eq!(d.backend(), None, "not the one the configuration names");
    assert_eq!((&d.workspace, d.workspace.name()), (&Workspace::Odd, None));
}

#[test]
fn a_backend_that_may_be_in_a_file_nobody_read() {
    let made = Made::new(&[("big/a.tf", ""), ("many/zz.tf", S3), ("few/zz.tf", S3)]);
    made.write("repo/big/b.tf", &"#".repeat(300 << 10));
    for at in 0..130 {
        made.write(&format!("repo/many/{at:03}.tf"), "# acme\n");
        made.write(&format!("repo/few/{at:03}.json"), "");
    }
    let checkout = made.open();
    let root = |path| checkout.root(path).unwrap();
    assert_eq!(root("big").config.unread, ["b.tf"]);
    assert_eq!(root("big").backend(), None, "it isn't called local");
    assert_eq!(root("many").config.unread.len(), 11);
    assert_eq!(root("many").backend(), None);
    assert_eq!(root("few").backend().unwrap().kind, "s3", "only configuration is counted");
}

#[test]
fn a_root_may_be_tofus() {
    let lock = "provider \"registry.opentofu.org/hashicorp/random\" {\n  version = \"3.6.3\"\n}\n";
    let made = Made::new(&[
        ("plain/main.tf", ""),
        ("files/main.tofu", ""),
        ("locked/main.tf", ""),
        ("locked/.terraform.lock.hcl", lock),
        ("envs/dev/main.tf", ""),
        ("envs/.opentofu-version", "1.8.3\n"),
        ("both/main.tf", ""),
        ("both/.tool-versions", "opentofu 1.8.3\nterraform 1.9.0\n"),
    ]);
    let checkout = made.open();
    let tofu = |path| checkout.root(path).unwrap().tofu;
    assert_eq!(tofu("plain"), None);
    assert_eq!(tofu("files"), Some(OpenTofu::Files));
    assert_eq!(tofu("locked"), Some(OpenTofu::Locked));
    assert_eq!(tofu("envs/dev").unwrap().to_string(), "tofu pinned in .opentofu-version");
    assert_eq!(checkout.root("envs/dev").unwrap().wanted.pin, None);
    assert_eq!(tofu("both"), None, "who has both of them says nothing of this root");
}

#[test]
fn a_workspace_has_a_name_that_is_no_path() {
    for name in ["default", "acme-stage", "eu_1.2", "a@b", "..x"] {
        assert!(is_workspace(name), "{name}");
    }
    let long = "a".repeat(91);
    for name in ["", ".", "..", "a/b", "a\\b", "a b", "é", "-destroy", "a\nb", &long] {
        assert!(!is_workspace(name), "{name}");
    }
}

#[test]
fn a_persons_own_folder_is_never_gone_through() {
    let made = Made::new(&[("main.tf", "")]);
    let open = |top: &str, home: &str| Checkout::open(&made.path(top), &made.path(home));
    assert!(open("repo", "repo").is_none(), "their own, with a repository in it");
    assert!(open("", "repo").is_none(), "what it is in");
    let home = made.path("home");
    let above = home.ancestors().last().unwrap();
    assert!(Checkout::open(above, &home).is_none(), "the whole disk");
    assert!(open("nothing", "home").is_none());
    assert!(open("repo/main.tf", "home").is_none());
    assert!(open("repo", "home").is_some());
    // Without git's own folder only what is asked for is read.
    made.write("plain/main.tf", "");
    let plain = open("plain", "home").unwrap();
    assert_eq!(plain.walk(), None);
    assert!(plain.root("").is_some());
}

#[test]
fn a_folder_anywhere_is_read_in_the_checkout_it_is_in() {
    let made = Made::new(&[("envs/dev/main.tf", S3), (".terraform-version", "1.17.1")]);
    made.write("plain/main.tf", S3);
    let root = |folder: &str| root_at(&made.path(folder), &made.path("home"));
    let dev = root("repo/envs/dev").unwrap();
    assert_eq!(dev.backend().unwrap().kind, "s3");
    assert!(dev.wanted.pin.is_some(), "what stands above it counts");
    assert_eq!(root("plain").unwrap().backend().unwrap().kind, "s3", "in no checkout");
    for none in ["home", "", "gone", "repo/envs/dev/main.tf"] {
        assert!(root(none).is_none(), "{none:?}");
    }
    // A home that is a repository, for what is kept in it.
    made.write("home/.git/config", "");
    made.write("home/infra/main.tf", S3);
    assert_eq!(root("home/infra").unwrap().backend().unwrap().kind, "s3");
    assert!(root("home").is_none());
}

#[test]
fn what_a_plan_runs_is_read_of_its_modules_too() {
    let made = Made::new(&[
        ("dev/main.tf", "module \"net\" {\n  source = \"../net\"\n}\ndata \"http\" \"a\" {}\n"),
        ("dev/half.tf", "resource \"aws_vpc\" {"),
        (
            "net/main.tf",
            "data \"external\" \"a\" {}\nresource \"aws_vpc\" \"a\" {\n  provisioner \
             \"local-exec\" {}\n}\ndata \"terraform_remote_state\" \"b\" {\n  backend = \
             \"s3\"\n  config = {\n    bucket = \"acme\"\n    key = \"b\"\n  }\n}\n",
        ),
        (
            "dev/.terraform/modules/modules.json",
            r#"{"Modules":[{"Key":"","Source":"","Dir":"."},{"Key":"net","Source":"../net","Dir":"../net"},{"Key":"far","Source":"x","Dir":"../../elsewhere"}]}"#,
        ),
        (
            "dev/.terraform.lock.hcl",
            "provider \"registry.terraform.io/hashicorp/aws\" {\n  version = \"6.2.0\"\n}\n",
        ),
        ("plain/main.tf", "resource \"aws_vpc\" \"a\" {}\n"),
    ]);
    let risks = |folder: &str| made.open().risks(&made.path(&format!("repo/{folder}")));
    let expected = [
        Risk::Runs("data.external".into()),
        Risk::Fetches("data.http".into()),
        Risk::State("s3 · acme/b".into()),
        Risk::Provisioner,
        Risk::Unread("../../elsewhere".into()),
        Risk::Unread("half.tf".into()),
        Risk::Provider("registry.terraform.io/hashicorp/aws".into()),
    ];
    assert_eq!(risks("dev").unwrap(), expected.into());
    assert_eq!(risks("plain").unwrap(), BTreeSet::new());
    assert_eq!(made.open().risks(&made.path("home")), None);
}

#[test]
fn a_path_that_somebody_names_leads_only_down() {
    let made = Made::new(&[("envs/dev/saved.tfplan", "plan"), ("envs/dev/main.tf", "")]);
    made.write("secret.tfplan", "theirs");
    let checkout = made.open();
    let read =
        |path: &str| checkout.open_file(path).map(|file| std::io::read_to_string(file).unwrap());
    assert_eq!(read("envs/dev/saved.tfplan").unwrap(), "plan");
    assert_eq!(checkout.named_folder("./envs/dev/").unwrap(), "envs/dev");
    assert_eq!(
        (checkout.named_folder("").unwrap(), checkout.named_folder(".").unwrap()),
        Default::default()
    );
    for path in
        ["../secret.tfplan", "/etc/hosts", "~/a", "envs/../../secret.tfplan", "C:a", "a\\b", "a\0"]
    {
        assert_eq!(read(path).unwrap_err(), NotOurs::NoPath, "{path:?}");
        assert_eq!(checkout.named_folder(path).unwrap_err(), NotOurs::NoPath, "{path:?}");
    }
    assert_eq!(read("envs/gone").unwrap_err(), NotOurs::Missing);
    assert_eq!(read("envs/dev").unwrap_err(), NotOurs::NoFile);
    assert_eq!(checkout.named_folder("envs/dev/main.tf").unwrap_err(), NotOurs::NoFolder);
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        symlink(made.path("secret.tfplan"), made.path("repo/away.tfplan")).unwrap();
        symlink(made.path("home"), made.path("repo/away")).unwrap();
        symlink("envs/dev", made.path("repo/dev")).unwrap();
        assert_eq!(read("away.tfplan").unwrap_err(), NotOurs::Outside);
        assert_eq!(checkout.named_folder("away").unwrap_err(), NotOurs::Outside);
        assert_eq!(read("dev/saved.tfplan").unwrap(), "plan");
        assert_eq!(checkout.named_folder("dev").unwrap(), "envs/dev", "by where it is");
    }
}

#[test]
fn a_plans_files_are_told_by_what_is_in_them() {
    let modules = r#"{"Modules":[{"Key":"net","Source":"../net","Dir":"../net"}]}"#;
    let made = Made::new(&[
        ("dev/main.tf", "# one\n"),
        ("dev/dev.tfvars", "a = 1\n"),
        ("dev/notes.md", ""),
        ("net/main.tf", ""),
        ("dev/.terraform/modules/modules.json", modules),
    ]);
    let home = made.path("home");
    let now = || contents_at(&made.path("repo/dev"), &home).unwrap();
    let before = now();
    let is_other = |path: &str, text: &str| {
        let path = made.path(&format!("repo/{path}"));
        let there = fs::read(&path).ok();
        // Moved in, with the date that it had somewhere else.
        let date = fs::metadata(made.path("repo/dev/main.tf")).unwrap().modified().unwrap();
        fs::write(&path, text).unwrap();
        fs::File::options().write(true).open(&path).unwrap().set_modified(date).unwrap();
        let is_other = now() != before;
        match there {
            Some(bytes) => fs::write(&path, bytes).unwrap(),
            None => fs::remove_file(&path).unwrap(),
        }
        assert!(now() == before, "{path:?}: written again as it was, it is the same");
        is_other
    };
    assert!(is_other("dev/main.tf", "# two\n"));
    assert!(is_other("dev/dev.tfvars", "a = 2\n"));
    assert!(is_other("net/main.tf", "# a module's\n"));
    assert!(is_other("dev/new.auto.tfvars", ""));
    assert!(is_other("dev/.terraform.lock.hcl", ""));
    assert!(!is_other("dev/notes.md", "more"));
    assert!(contents_at(&home, &home).is_none(), "nobody's home is read");
}

#[test]
fn the_walk_has_its_ends() {
    let made = Made::new(&[("main.tf", ""), (".hidden/main.tf", ""), ("vendor/main.tf", "")]);
    let walk = || made.open().walk().unwrap();
    assert!(walk().folders.keys().eq([""]) && !walk().is_cut);
    made.write(&format!("repo/{}main.tf", "a/".repeat(9)), "");
    assert!(walk().folders.keys().eq([""]) && walk().is_cut, "a deeper one is said to be missing");
}

#[cfg(unix)]
#[test]
fn no_link_leads_out_of_the_checkout() {
    use std::os::unix::fs::symlink;

    let made = Made::new(&[("shared/backend.tf", S3), ("net/main.tf", ""), ("own/main.tf", "")]);
    made.write("home/token", "acme-hunter2-SECRET");
    made.write("home/repo/main.tf", S3);
    made.write("home/state.json", r#"{"backend":{"type":"gcs","config":{"bucket":"SECRET"}}}"#);
    fs::create_dir_all(made.path("repo/net/.terraform")).unwrap();
    let link = |from: &str, to: &str| symlink(made.path(from), made.path(to)).unwrap();
    link("home/token", "repo/net/.terraform/environment");
    link("home/state.json", "repo/net/.terraform/terraform.tfstate");
    link("home/token", "repo/net/token.tf");
    link("home/repo", "repo/away");
    link("home", "repo/own/terraform.tfstate.d");
    // One inside it is what a person makes to share a backend.
    link("repo/shared/backend.tf", "repo/net/backend.tf");

    let checkout = made.open();
    let net = checkout.root("net").unwrap();
    assert_eq!(net.workspace, Workspace::Odd);
    assert_eq!(net.unread, [".terraform/environment", ".terraform/terraform.tfstate"]);
    assert_eq!(net.config.unread, ["token.tf"]);
    assert_eq!(net.config.backend.as_ref().unwrap().kind, "s3");
    assert!(!format!("{net:?}").contains("SECRET"));
    assert!(checkout.root("away").is_none());
    assert!(checkout.walk().unwrap().folders.keys().eq(["net", "own", "shared"]));
    let own = checkout.root("own").unwrap();
    assert_eq!((own.local_workspaces, own.has_local_state), (Vec::new(), Some(false)));
    made.write("repo/own/.terraform/environment", "repo");
    assert_eq!(checkout.root("own").unwrap().has_local_state, None, "it is outside, by a link");

    // A pipe would wait for ever.
    let pipe = made.path("repo/own/pipe.tf");
    assert!(std::process::Command::new("mkfifo").arg(pipe).status().unwrap().success());
    assert_eq!(checkout.root("own").unwrap().config.unread, ["pipe.tf"]);
}

#[test]
fn a_state_elsewhere_is_not_looked_for() {
    let made = Made::new(&[
        ("in/main.tf", &local_backend("path = \"../acme.tfstate\"")),
        ("acme.tfstate", ""),
        ("out/main.tf", &local_backend("path = \"../../home/acme.tfstate\"")),
        ("share/main.tf", &local_backend("path = \"//acme.test/share/acme.tfstate\"")),
    ]);
    made.write("home/acme.tfstate", "");
    let state = |path| made.open().root(path).unwrap().has_local_state;
    assert_eq!(state("in"), Some(true));
    assert_eq!(state("out"), None);
    assert_eq!(state("share"), None);
}

/// Whether an agent may be shown the state of the root in `net`, by what stands there.
fn keeps_state(made: &Made) -> bool {
    let checkout = made.open();
    checkout.keeps_state(&checkout.root("net").unwrap(), &made.path("repo/net"))
}

fn local_backend(settings: &str) -> String {
    format!("terraform {{\n  backend \"local\" {{\n    {settings}\n  }}\n}}\n")
}

#[test]
fn a_state_of_the_checkouts_is_a_file_of_it() {
    let made = Made::new(&[("net/main.tf", "")]);
    assert!(keeps_state(&made), "the usual one, though there is none yet");
    let long = format!("path = \"/{}acme.tfstate\"", "./".repeat(600));
    for (settings, is_kept) in [
        ("path = \"../states/net.tfstate\"", true),
        ("workspace_dir = \"states\"", true),
        ("path = \"../../home/acme.tfstate\"", false),
        ("path = \"/acme.tfstate\"", false),
        ("path = \"~/acme.tfstate\"", false),
        ("path = \"//acme.test/share/acme.tfstate\"", false),
        ("workspace_dir = \"../../home\"", false),
        // What can't be told: terraform may go somewhere else than is read here.
        ("path = var.state", false),
        ("path = \"${var.folder}/acme.tfstate\"", false),
        ("path = \"\"", false),
        ("path = \"a://b@/../../../../home/acme.tfstate\"", false),
        (&long, false),
    ] {
        made.write("repo/net/main.tf", &local_backend(settings));
        assert_eq!(keeps_state(&made), is_kept, "{settings}");
    }

    // What `init` wrote down is what terraform goes by.
    let written = |backend: &str| {
        let json = format!("{{\"version\":3,\"backend\":{backend}}}");
        made.write("repo/net/.terraform/terraform.tfstate", &json);
        keeps_state(&made)
    };
    made.write("repo/net/main.tf", "");
    assert!(written(r#"{"type":"local","config":{"path":null,"workspace_dir":null}}"#));
    assert!(!written(r#"{"type":"local","config":{"path":"/acme.tfstate"}}"#));
    assert!(!written(r#"{"type":"local","config":{"path":["acme.tfstate"]}}"#));
    assert!(!written(r#"{"type":"s3","config":{"bucket":"acme","key":"net"}}"#));
    assert!(!written("7"));
    assert!(written("null"));
    made.write("repo/net/.terraform/environment", "a/b");
    assert!(!keeps_state(&made));
    made.write("repo/net/.terraform/environment", "live");
    assert!(keeps_state(&made));
    made.write("repo/net/big.tf", &" ".repeat(300 << 10));
    assert!(!keeps_state(&made), "it may name another backend");
}

#[cfg(unix)]
#[test]
fn a_link_out_of_the_checkout_leads_to_no_state_of_it() {
    use std::os::unix::fs::symlink;

    let made = Made::new(&[("net/main.tf", ""), ("states/net.tfstate", "")]);
    made.write("home/acme/acme.tfstate", "");
    let is_kept_by = |to: &str, at: &str| {
        let at = made.path(at);
        symlink(made.path(to), &at).unwrap();
        let is_kept = keeps_state(&made);
        fs::remove_file(at).unwrap();
        is_kept
    };
    assert!(is_kept_by("repo/states/net.tfstate", "repo/net/terraform.tfstate"));
    assert!(!is_kept_by("home/acme/acme.tfstate", "repo/net/terraform.tfstate"));
    assert!(!is_kept_by("home/later.tfstate", "repo/net/terraform.tfstate"), "not there yet");
    assert!(!is_kept_by("home/acme", "repo/net/terraform.tfstate.d"));
    // The system goes to `~/acme` first, and from there up. As it is written the path is
    // `repo/net/acme/acme.tfstate`.
    made.write("repo/net/main.tf", &local_backend("path = \"there/../acme/acme.tfstate\""));
    made.write("repo/net/acme/acme.tfstate", "");
    assert!(!is_kept_by("home/acme", "repo/net/there"));
}

#[test]
#[ignore = "measures, in release"]
fn how_long_a_large_checkout_takes() {
    let body = "resource \"aws_instance\" \"acme\" {\n  tags = { team = \"acme\" }\n}\n".repeat(60);
    let made = Made::new(&[]);
    for folder in 0..2_000 {
        made.write(&format!("repo/envs/{folder}/main.tf"), S3);
        for file in 0..5 {
            made.write(&format!("repo/envs/{folder}/{file}.tf"), &body);
        }
    }
    let checkout = made.open();
    let started = std::time::Instant::now();
    let listing = checkout.walk().unwrap();
    println!("{} folders walked in {:?}", listing.folders.len(), started.elapsed());
    let started = std::time::Instant::now();
    let read = checkout.read(&listing);
    println!("12,000 files read in {:?}", started.elapsed());
    let started = std::time::Instant::now();
    println!("{} guessed in {:?}", guess(&listing, &read).len(), started.elapsed());
    let started = std::time::Instant::now();
    assert!(checkout.root("envs/7").is_some());
    println!("one root in {:?}", started.elapsed());
}
