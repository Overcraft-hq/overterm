//! The scripts, run by this computer's own `sh` in a folder that stands in for a container:
//! the `kubectl` here is a script that keeps what it was told, and runs what follows its `--`.

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};

use overterm_kube_detail::object::Place;
use overterm_kube_rows::kind::Kind;

use super::*;
use crate::proxy::tests as proxies;

const PLAIN: &str = "contexts: [{name: shop, context: {cluster: shop, user: nobody}}]\n";

struct Stage {
    kubectls: Kubectls,
    context: Context,
    /// The container's folders.
    root: PathBuf,
    told: PathBuf,
    _world: proxies::World,
}

impl Stage {
    fn new() -> Self {
        let world = proxies::World::new(PLAIN);
        let context = world.contexts().get("shop").unwrap().clone();
        let (program, told) = (world.home.join("kubectl"), world.home.join("told"));
        let script = format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\n\
             while [ \"$1\" != -- ]; do shift; done\nshift\nexec \"$@\"\n",
            told.display()
        );
        fs::write(&program, script).unwrap();
        fs::set_permissions(&program, PermissionsExt::from_mode(0o755)).unwrap();
        // As the system has it, without a link in it.
        let root = fs::canonicalize(&world.home).unwrap().join("container");
        fs::create_dir(&root).unwrap();
        let kubectls = Kubectls {
            platform: world.platform.clone(),
            processes: world.processes.clone(),
            environment: world.environment.clone().with("PATH", "/usr/bin:/bin"),
            helm: None,
            set: Some(program.to_str().unwrap().into()),
        };
        Self { kubectls, context, root, told, _world: world }
    }

    fn path(&self, of: &str) -> String {
        self.root.join(of).to_str().unwrap().to_owned()
    }

    fn runs(&self, script: &str, words: &[&str], input: Option<&[u8]>) -> (Ended, Vec<u8>) {
        let at = (Some("shop"), "cart-0", "web");
        let within = within::LISTS_WITHIN;
        let exec = within::exec(at, script, words, input.map(Into::into), within);
        let answer = Arc::new(Mutex::new(Vec::new()));
        let hears = {
            let answer = answer.clone();
            move |more: &[u8]| {
                lock(&answer).extend_from_slice(more);
                true
            }
        };
        let ended = self.kubectls.execs(&self.context, exec, Box::new(hears), &Cancel::new());
        (ended.unwrap(), std::mem::take(&mut *lock(&answer)))
    }

    fn lists(&self, folder: &str, most: &str) -> Result<Listing, i32> {
        let (ended, answer) = self.runs(within::lists(), &[folder, most], None);
        if ended.code == 0 { Ok(Listing::read(&answer, true)) } else { Err(ended.code) }
    }

    fn takes(
        &self,
        path: &str,
        is_folder: bool,
        held: &[&str],
        to: &Path,
    ) -> Result<Copied, String> {
        let words: Vec<_> = std::iter::once(path).chain(held.iter().copied()).collect();
        let (ended, answer) = self.runs(&within::takes(is_folder), &words, None);
        if let Some(why) = within::why(&ended, "it") {
            return Err(why);
        }
        let to = To { path: to.to_owned(), replaces: false };
        let mut made = if is_folder { Made::folder(to)? } else { Made::file(to)? };
        made.hears(&answer);
        made.ends()
    }

    fn puts(&self, folder: &str, name: &str, size: usize, how: &str, file: &[u8]) -> i32 {
        let what = if how == "folder" { Puts::Folder } else { Puts::New };
        let words = [folder, name, &size.to_string(), how];
        self.runs(within::puts(what).0, &words, Some(file)).0.code
    }
}

#[test]
fn a_folder_is_listed_with_whatever_names_are_in_it() {
    let stage = Stage::new();
    for name in ["-rf", ".hidden", "a b", "line\nbreak", "tab\there", "$(touch it)"] {
        fs::write(stage.root.join(name), "four").unwrap();
    }
    fs::create_dir(stage.root.join("src")).unwrap();
    symlink("/nowhere", stage.root.join("gone")).unwrap();
    let listing = stage.lists(&stage.path(""), "50").unwrap();
    let all: Vec<_> = listing.entries.iter().map(|it| (&*it.shown, it.size)).collect();
    let wanted = [
        ("src", None),
        ("$(touch it)", Some(4)),
        ("-rf", Some(4)),
        (".hidden", Some(4)),
        ("a b", Some(4)),
        ("gone", None),
        ("line\\u{a}break", Some(4)),
        ("tab\\u{9}here", Some(4)),
    ];
    assert_eq!(all, wanted);
    let told = fs::read_to_string(&stage.told).unwrap();
    let head = "--context=shop\nexec\n--namespace=shop\n--container=web\npod/cart-0\n--\nsh\n-c\n";
    assert!(told.starts_with(head), "{told}");
    let cut = stage.lists(&stage.path(""), "3").unwrap();
    assert!(cut.is_cut && cut.entries.len() == 3);
    assert_eq!(stage.lists(&stage.path("nowhere"), "3"), Err(41));
}

#[test]
fn a_file_and_a_folder_come_out() {
    let stage = Stage::new();
    let out = tempfile::tempdir().unwrap();
    fs::create_dir_all(stage.root.join("app/conf d")).unwrap();
    fs::write(stage.root.join("app/conf d/it"), "one\ntwo").unwrap();
    symlink("/etc/passwd", stage.root.join("app/link")).unwrap();
    let file = stage.takes(&stage.path("app/conf d/it"), false, &[], &out.path().join("it"));
    assert_eq!(file.unwrap().bytes, 7);
    assert_eq!(fs::read_to_string(out.path().join("it")).unwrap(), "one\ntwo");
    let folder = stage.takes(&stage.path("app"), true, &[], &out.path().join("app")).unwrap();
    assert_eq!((folder.files, &*folder.named), (1, &["./link".to_owned()][..]));
    assert_eq!(fs::read_to_string(out.path().join("app/conf d/it")).unwrap(), "one\ntwo");
    assert!(!out.path().join("app/link").exists());
    assert!(stage.takes(&stage.path("app"), false, &[], &out.path().join("no")).is_err());
    let none = stage.takes(&stage.path("app/link"), false, &[], &out.path().join("no"));
    assert!(none.unwrap_err().contains("what it leads to"));
}

#[test]
fn what_a_secret_put_there_stays_whatever_way_leads_to_it() {
    let stage = Stage::new();
    let out = tempfile::tempdir().unwrap();
    fs::create_dir_all(stage.root.join("run/keys")).unwrap();
    fs::create_dir(stage.root.join("run-2")).unwrap();
    fs::write(stage.root.join("run/keys/token"), "s3cret").unwrap();
    fs::write(stage.root.join("run-2/open"), "open").unwrap();
    // As `/var/run` is one to `/run`.
    symlink("run", stage.root.join("var")).unwrap();
    symlink("run/keys", stage.root.join("way")).unwrap();
    let held = stage.path("var/keys");
    let takes = |of: &str, is_folder| {
        stage.takes(&stage.path(of), is_folder, &[&held, "/proc"], &out.path().join("it"))
    };
    for of in ["run/keys/token", "var/keys/token", "way/token"] {
        assert!(takes(of, false).unwrap_err().contains("a Secret, a ConfigMap"), "{of}");
    }
    for of in ["run/keys", "way", "run", "var", ""] {
        assert!(takes(of, true).unwrap_err().contains("a Secret, a ConfigMap"), "{of}");
    }
    // A file that is one by itself.
    let one = stage.path("run/keys/token");
    let file = stage.takes(&one, false, &[&one], &out.path().join("it"));
    assert!(file.unwrap_err().contains("a Secret, a ConfigMap"));
    assert_eq!(fs::read_dir(out.path()).unwrap().count(), 0);
    assert_eq!(takes("run-2", true).unwrap().files, 1);
}

#[test]
fn a_file_goes_in_whole_or_not_at_all() {
    let stage = Stage::new();
    let folder = stage.path("");
    let there = |name: &str| fs::read_to_string(stage.root.join(name)).ok();
    assert_eq!(stage.puts(&folder, "-a b", 3, "new", b"one"), 0);
    assert_eq!(there("-a b").as_deref(), Some("one"));
    assert_eq!(stage.puts(&folder, "-a b", 3, "new", b"two"), 44);
    assert_eq!(stage.puts(&folder, "-a b", 9, "replaces", b"two"), 45);
    assert_eq!(there("-a b").as_deref(), Some("one"));
    assert_eq!(stage.puts(&folder, "-a b", 3, "replaces", b"two"), 0);
    assert_eq!(there("-a b").as_deref(), Some("two"));
    assert_eq!(stage.puts(&stage.path("nowhere"), "a", 0, "new", b""), 41);
    fs::create_dir(stage.root.join("folder")).unwrap();
    assert_eq!(stage.puts(&folder, "folder", 0, "replaces", b""), 46);
    // A link goes, and what it led to stays.
    symlink("-a b", stage.root.join("link")).unwrap();
    assert_eq!(stage.puts(&folder, "link", 1, "new", b"x"), 44);
    assert_eq!(stage.puts(&folder, "link", 1, "replaces", b"x"), 0);
    assert_eq!((there("link").as_deref(), there("-a b").as_deref()), (Some("x"), Some("two")));
    assert_eq!(fs::read_dir(&stage.root).unwrap().count(), 3, "nothing half done is left");
}

#[test]
fn a_folder_goes_in_whole_and_into_none_that_is_there() {
    let stage = Stage::new();
    let here = tempfile::tempdir().unwrap();
    let from = here.path().join("site");
    let deep = "d".repeat(120);
    fs::create_dir_all(from.join(&deep)).unwrap();
    fs::create_dir(from.join("empty")).unwrap();
    fs::write(from.join("-a b"), "one").unwrap();
    fs::write(from.join(&deep).join("ü.sh"), vec![b'x'; 700]).unwrap();
    fs::set_permissions(from.join(&deep).join("ü.sh"), PermissionsExt::from_mode(0o700)).unwrap();
    symlink("/etc", from.join("way")).unwrap();
    let packed = within::Packed::of(&from).unwrap();
    assert_eq!((packed.files, packed.bytes, packed.left_out), (2, 703, 1));
    assert_eq!(packed.named, ["way"]);
    let (folder, tar) = (stage.path(""), &packed.tar);
    let size = tar.len();
    // Cut short, it isn't unpacked at all.
    assert_eq!(stage.puts(&folder, "site", size, "folder", &tar[..size - 1024]), 45);
    assert_eq!(fs::read_dir(&stage.root).unwrap().count(), 0);
    assert_eq!(stage.puts(&folder, "site", size, "folder", tar), 0);
    let there = stage.root.join("site");
    assert_eq!(fs::read_to_string(there.join("-a b")).unwrap(), "one");
    let file = fs::metadata(there.join(&deep).join("ü.sh")).unwrap();
    assert_eq!((file.len(), file.permissions().mode() & 0o111 != 0), (700, true));
    assert!(there.join("empty").is_dir() && fs::symlink_metadata(there.join("way")).is_err());
    // What has the name stays as it is, a file, a folder or a link.
    fs::write(there.join("mine"), "").unwrap();
    symlink("site", stage.root.join("link")).unwrap();
    for name in ["site", "link"] {
        assert_eq!(stage.puts(&folder, name, size, "folder", tar), 44);
    }
    assert!(there.join("mine").exists());
    assert_eq!(fs::read_dir(&stage.root).unwrap().count(), 2, "nothing half done is left");
}

#[test]
fn a_context_that_is_read_only_or_a_pod_made_anew_gets_nothing() {
    use futures::executor::block_on;
    use overterm_kube_fake::Reply;

    use crate::change::READ_ONLY;
    use crate::settings::ContextSettings;
    use crate::ways::tests::{ALL, World, contexts_set};

    let world = World::new();
    let place = Place::new(Kind::pods(), "Pod", Some("shop"), "cart-0");
    let pod = r#"{"metadata": {"uid": "u-2"}, "spec": {"containers": [{"name": "web"}]}}"#;
    let home = Home { container: "web".into(), folder: "/".into(), held: Vec::new() };
    let mut entry = Entry {
        context: world.context("shop").clone(),
        place: place.clone(),
        inside: Inside::Files,
        containers: vec!["web".into()],
        image: None,
        note: None,
        uid: Some("u-1".into()),
        homes: vec![home.clone()],
    };
    world.fake.says(&place.path(), Some(Reply::json(200, pod)));
    let puts = |entry: &Entry, name: &str| {
        let file = b"it".to_vec();
        block_on(world.ways.copies_in(entry, &home, "/tmp", name, file, Puts::New)).unwrap_err()
    };
    assert!(puts(&entry, "a").contains("isn't the one any more"));
    entry.uid = Some("u-2".into());
    // This far, and nobody here runs anything.
    assert!(puts(&entry, "a").contains("Nobody runs anything"));
    assert!(puts(&entry, "../a").contains("can't be copied"));
    // Marked otherwise since it was asked, and asked with the mark known.
    let was = entry.context.clone();
    let marks = |of: ContextSettings| {
        let all = contexts_set(ALL, &BTreeMap::from([("shop".to_owned(), of)]));
        world.ways.tell(&all);
        all.get("shop").unwrap().clone()
    };
    let read_only = marks(ContextSettings { writable: Some(false), ..Default::default() });
    assert!(puts(&entry, "a").contains("another cluster, user or class"));
    entry.context = read_only;
    assert_eq!(puts(&entry, "a"), READ_ONLY);
    entry.context = marks(ContextSettings { shells: Some(false), ..Default::default() });
    let none = block_on(world.ways.lists(&entry, &home, "/")).unwrap_err();
    assert!(none.contains("shells"), "{none}");
    marks(ContextSettings::default());
    entry.context = was;
    let all = block_on(world.ways.copies_out(
        &entry,
        &home,
        "/",
        true,
        To { path: "/nowhere/it".into(), replaces: false },
    ));
    assert!(all.unwrap_err().contains("all that the container has"));
}
