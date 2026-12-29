use std::fs;

use jiff::SignedDuration;

use super::*;
use crate::git::tests::Repository;
use crate::rules::Class;

/// A checkout with something of each kind in it.
fn shop() -> Repository {
    let shop = Repository::new(&["package.json", "src/app.ts"]);
    fs::write(shop.path().join(".gitignore"), "node_modules\ndist\n").unwrap();
    shop.commit();
    for file in ["node_modules/pkg/index.js", "dist/app.js", "assets/blob.bin"] {
        shop.write(file);
    }
    shop
}

struct Desk {
    shop: Repository,
    cleaner: Cleaner,
    known: Known,
    source: Source,
}

fn quiet(_: &Path) -> Option<Live> {
    Some(Live::quiet(Timestamp::now()))
}

impl Desk {
    fn new(shop: Repository) -> Self {
        let home = shop.platform.folders().path(Folder::Home).to_owned();
        let known = Known::new(&Computer, &home, [shop.path().to_owned()]);
        let source = Source::Folders { root: home, volume: None, is_partial: false };
        let cleaner = Cleaner::switched_on(&shop.platform);
        Self { shop, cleaner, known, source }
    }

    fn around<'a>(&'a self, watch: Watch<'a>) -> Around<'a> {
        Around { known: &self.known, git: self.shop.asked(), watch }
    }

    fn item(&self, path: &Path, class: Option<Class>) -> Item {
        let look = Computer.look(path).unwrap();
        let item = Item::new(path.to_owned(), look.identity, Timestamp::now());
        Item { class, is_ruled: true, size: Some(10), ..item }
    }

    /// Of the checkout.
    fn listed(&self, path: &str, class: Class) -> Item {
        self.item(&self.shop.path().join(path), Some(class))
    }

    fn agreed(&self, items: Vec<Item>) -> Agreed {
        // As if everything had been well when it was asked.
        let source = self.source.clone();
        Agreed(Asked { question: Question::default(), items, source, is_forever: false })
    }

    fn go(&self, items: Vec<Item>, watch: Watch<'_>) -> Outcome {
        self.cleaner.go(self.agreed(items), self.around(watch))
    }

    /// Why this one stays.
    fn why(&self, item: Item, watch: Watch<'_>) -> String {
        let path = item.path.clone();
        let outcome = self.go(vec![item], watch);
        assert!(outcome.gone.is_empty() && path.symlink_metadata().is_ok(), "{outcome:?}");
        outcome.left[0].why.clone()
    }

    fn trash(&self) -> Vec<String> {
        let trash = self.shop.platform.trash();
        // A file of the test's own says where the trash is.
        let probe = self.shop.path().join("probe");
        fs::write(&probe, "").unwrap();
        let landed = trash.put(&probe).unwrap();
        let names = fs::read_dir(landed.parent().unwrap()).unwrap();
        let names = names.map(|entry| entry.unwrap().file_name().into_string().unwrap());
        names.filter(|name| !name.starts_with("probe")).collect()
    }
}

#[test]
fn what_was_agreed_to_goes_to_the_trash_and_nothing_else() {
    let desk = Desk::new(shop());
    let items =
        vec![desk.listed("node_modules", Class::Dependencies), desk.listed("dist", Class::Build)];
    let words = |items: &[(Item, Place)], left: &[Left]| {
        assert_eq!((items.len(), left.len()), (2, 0));
        assert_eq!(items[0].1, Place::Checkout(desk.shop.path().to_owned()));
        Question { typed: Some("2 folders".to_owned()), ..Question::default() }
    };
    let asked = desk.cleaner.ask_to_move(items, &desk.source, desk.around(&quiet), words).unwrap();
    assert!(desk.shop.path().join("dist").exists(), "asking moves nothing");
    assert_eq!(asked.agreed("2 folder"), None);
    let agreed = asked.agreed(" 2 folders ").unwrap();
    let outcome = desk.cleaner.go(agreed, desk.around(&quiet));
    assert_eq!((outcome.gone.len(), outcome.left.len()), (2, 0), "{outcome:?}");
    for (path, is_there) in
        [("node_modules", false), ("dist", false), ("src/app.ts", true), ("assets/blob.bin", true)]
    {
        assert_eq!(desk.shop.path().join(path).exists(), is_there, "{path}");
    }
    let mut trash = desk.trash();
    trash.sort();
    assert_eq!(trash, ["dist", "node_modules"]);
    assert!(outcome.said(&desk.known.home).is_empty());
}

/// A tab has the checkout by another path than the scan.
#[test]
fn a_checkout_is_the_same_one_by_another_path() {
    let desk = Desk::new(shop());
    let other = desk.shop.other_path();
    let known = Known::new(&Computer, &desk.known.home, [other.clone()]);
    let desk = Desk { known, ..desk };
    let why = desk.why(desk.listed("src", Class::Build), &quiet);
    assert!(why.contains("Read again now: No rule recognises “src”"), "{why}");
    let itself = desk.why(desk.item(desk.shop.path(), None), &quiet);
    assert!(itself.contains("is a checkout Overterm knows"), "{itself}");
    let dist = desk.listed("dist", Class::Build);
    let node_modules = desk.item(&other.join("node_modules"), Some(Class::Dependencies));
    let outcome = desk.go(vec![dist], &quiet);
    assert_eq!(outcome.gone, [desk.shop.path().join("dist")], "{outcome:?}");
    // The scan's path is the other one.
    let source = Source::Folders { root: other.clone(), volume: None, is_partial: false };
    let outcome = Desk { source, ..desk }.go(vec![node_modules], &quiet);
    assert_eq!(outcome.gone, [other.join("node_modules")], "{outcome:?}");
}

#[test]
fn a_row_says_at_once_why_it_isnt_offered() {
    let desk = Desk::new(shop());
    desk.shop.write("vendor/lib/.git");
    desk.shop.write("vendor/lib/dist/x");
    let why = |path: &str, class, is_forever| {
        let item = desk.listed(path, class);
        desk.cleaner.refusal(&item, &desk.source, &desk.known, is_forever)
    };
    assert_eq!(why("dist", Class::Build, false), None);
    assert_eq!(why("dist", Class::Build, true), None);
    assert_eq!(why("node_modules", Class::Dependencies, false), None);
    assert!(why("node_modules", Class::Dependencies, true).is_some(), "only build output");
    assert!(why("src", Class::Source, false).is_some());
    let nested = why("vendor/lib/dist", Class::Build, false).unwrap();
    assert!(nested.contains("inside “lib”, a git repository"), "{nested}");
}

#[test]
fn folders_go_on_a_mac_alone_and_caches_everywhere() {
    for (os, is_on) in [(Os::Mac, true), (Os::Linux, false), (Os::Windows, false)] {
        assert_eq!(moves_folders(os), is_on);
    }
    let desk = Desk::new(shop());
    let home = desk.known.home.clone();
    std::fs::create_dir_all(home.join(".gradle/caches/8")).unwrap();
    let cleaner = Cleaner { moves_folders: false, ..Cleaner::new(&desk.shop.platform) };
    let desk = Desk { cleaner, ..desk };
    let dist = || desk.listed("dist", Class::Build);
    let why = desk.why(dist(), &quiet);
    assert!(why.contains("folders stay"), "{why}");
    let is_refused =
        |is_forever| desk.cleaner.refusal(&dist(), &desk.source, &desk.known, is_forever).is_some();
    assert!(is_refused(false) && is_refused(true));
    let caches = desk.item(&home.join(".gradle/caches"), None);
    let desk = Desk { source: Source::Caches, ..desk };
    let outcome = desk.go(vec![caches], &quiet);
    assert_eq!(outcome.gone, [home.join(".gradle/caches")], "{outcome:?}");
    // By the list of the caches no folder of a checkout goes.
    desk.why(desk.listed("dist", Class::Build), &quiet);
}

#[test]
fn what_runs_in_it_keeps_it_there() {
    let desk = Desk::new(shop());
    let deps = || desk.listed("node_modules", Class::Dependencies);
    assert!(desk.why(deps(), &|_| None).contains("couldn’t be read in time"));
    let busy = |_: &Path| {
        let processes = Some(vec!["node (pid 7)".to_owned()]);
        Some(Live { processes, ..Live::quiet(Timestamp::now()) })
    };
    assert!(desk.why(deps(), &busy).contains("node (pid 7)"));
    let old =
        |_: &Path| Some(Live::quiet(Timestamp::now() - READ_FOR - SignedDuration::from_secs(1)));
    assert!(desk.why(deps(), &old).contains("too long ago"));
}

#[test]
fn it_is_read_again_and_goes_only_if_it_is_what_was_listed() {
    let desk = Desk::new(shop());
    let dist = desk.listed("dist", Class::Build);
    let old = Item { listed: Timestamp::now() - SignedDuration::from_secs(601), ..dist.clone() };
    assert!(desk.why(old, &quiet).contains("older than 10 minutes"));
    // Listed as something that the disk doesn't bear out.
    let assets = desk.listed("assets", Class::Build);
    assert!(desk.why(assets, &quiet).contains("Read again now: No rule recognises"));
    let as_deps = Item { class: Some(Class::Dependencies), ..dist.clone() };
    assert!(desk.why(as_deps, &quiet).contains("Its class changed"));
    // Another folder in its place.
    let top = desk.shop.path();
    fs::rename(top.join("dist"), top.join("before")).unwrap();
    desk.shop.write("dist/other.js");
    assert!(desk.why(dist, &quiet).contains("It changed since it was listed"));
    // Git tracks something in it now.
    let dist = desk.listed("dist", Class::Build);
    desk.shop.git(&["add", "--force", "dist/other.js"]);
    assert!(desk.why(dist, &quiet).contains("Git tracks files in “dist”"));
}

#[test]
fn a_repository_inside_keeps_it_there() {
    let desk = Desk::new(shop());
    desk.shop.write("node_modules/dep/.git/HEAD");
    let why = desk.why(desk.listed("node_modules", Class::Dependencies), &quiet);
    assert!(why.contains("holds a git repository — dep"), "{why}");
}

#[test]
fn a_repository_that_isnt_known_is_nobodys_to_clean() {
    let desk = Desk::new(shop());
    let known = Known::new(&Computer, &desk.known.home, []);
    let desk = Desk { known, ..desk };
    let why = desk.why(desk.listed("node_modules", Class::Dependencies), &quiet);
    assert!(why.contains("a git repository Overterm doesn’t know"), "{why}");
    let desk = Desk { source: Source::Caches, ..desk };
    let why = desk.why(desk.listed("assets", Class::Cache), &quiet);
    assert!(why.contains("a git repository Overterm doesn’t know"), "{why}");
}

#[test]
fn a_run_of_its_own_reaches_only_its_own_folders() {
    let desk = Desk::new(shop());
    let elsewhere = tempfile::tempdir().unwrap();
    let real = Computer.real(elsewhere.path()).unwrap();
    fs::create_dir(real.join("big")).unwrap();
    let source = Source::Folders { root: real.clone(), volume: None, is_partial: false };
    let desk = Desk { source, ..desk };
    let why = desk.why(desk.item(&real.join("big"), None), &quiet);
    assert!(why.contains("A test run reaches only"), "{why}");
}

#[test]
fn a_file_the_person_picked_goes_too() {
    let desk = Desk::new(shop());
    let file = desk.known.home.join("work/big.bin");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, "x").unwrap();
    let outcome = desk.go(vec![desk.item(&file, None)], &quiet);
    assert_eq!(outcome.gone, [file]);
}

/// The folder that `out` lies in is swapped while it is about to go.
#[cfg(unix)]
fn swapped(at: Step) -> (Desk, PathBuf, Outcome) {
    let desk = Desk::new(shop());
    let work = desk.known.home.join("work");
    for file in ["a/out/mine", "b/out/theirs", "c/out/rest"] {
        fs::create_dir_all(work.join(file).parent().unwrap()).unwrap();
        fs::write(work.join(file), "x").unwrap();
    }
    let items = vec![desk.item(&work.join("a/out"), None), desk.item(&work.join("c/out"), None)];
    let (from, once) = (work.clone(), std::cell::Cell::new(false));
    let meanwhile = move |step: Step, _: &Path| {
        if step == at && !once.replace(true) {
            fs::rename(from.join("a"), from.join("was")).unwrap();
            std::os::unix::fs::symlink(from.join("b"), from.join("a")).unwrap();
        }
    };
    let cleaner = Cleaner {
        moves_folders: true,
        meanwhile: Some(Box::new(meanwhile)),
        ..Cleaner::new(&desk.shop.platform)
    };
    let desk = Desk { cleaner, ..desk };
    let outcome = desk.go(items, &quiet);
    (desk, work, outcome)
}

#[cfg(unix)]
#[test]
fn a_link_in_the_way_stops_it() {
    let (desk, work, outcome) = swapped(Step::Checked);
    assert!(outcome.left[0].why.contains("is a link now or gone"), "{outcome:?}");
    assert!(work.join("was/out/mine").exists() && work.join("b/out/theirs").exists());
    assert_eq!(outcome.gone, [work.join("c/out")], "the others go on");
    assert_eq!(desk.trash(), ["out"]);
}

#[cfg(unix)]
#[test]
fn what_moved_instead_is_put_back_and_the_rest_stays() {
    let (desk, work, outcome) = swapped(Step::Held);
    assert!(outcome.gone.is_empty(), "{outcome:?}");
    assert!(outcome.left[0].why.contains("was put back"), "{outcome:?}");
    assert!(outcome.is_swapped);
    assert!(outcome.left[1].why.contains("the batch stopped"), "{outcome:?}");
    for file in ["was/out/mine", "b/out/theirs", "c/out/rest"] {
        assert!(work.join(file).exists(), "{file}");
    }
    assert!(desk.trash().is_empty());
}

fn row(item: Item) -> Row {
    Row { item, checkout: None, scan: PathBuf::new(), files: None, frees: None }
}

#[test]
fn build_output_is_deleted_for_good_when_its_name_is_typed() {
    let desk = Desk::new(shop());
    let deps = row(desk.listed("node_modules", Class::Dependencies));
    let left = desk.cleaner.ask_to_delete(&deps, &desk.source, desk.around(&quiet)).unwrap_err();
    assert!(left.why.contains("never a permanent delete"), "{left:?}");
    let dist = row(desk.listed("dist", Class::Build));
    let asked = desk.cleaner.ask_to_delete(&dist, &desk.source, desk.around(&quiet)).unwrap();
    assert_eq!(asked.agreed(""), None);
    let outcome = desk.cleaner.go(asked.agreed("dist").unwrap(), desk.around(&quiet));
    assert_eq!(outcome.gone, [desk.shop.path().join("dist")]);
    assert!(!desk.shop.path().join("dist").exists());
    assert!(desk.shop.path().join("node_modules/pkg/index.js").exists());
    assert!(desk.trash().is_empty());
}

#[test]
fn a_delete_that_stops_says_where() {
    let home = Path::new("/h");
    let partly = Partly {
        path: "/h/dist".into(),
        removed: 1_200,
        at: "a/b".to_owned(),
        why: "It was refused.".to_owned(),
    };
    let left = vec![Left::new(Path::new("/h/x"), "it runs")];
    let said = Outcome { left, partly: vec![partly], ..Outcome::default() }.said(home);
    assert!(said[0].contains("1,200 items removed, then it stopped at a/b: It was refused. What"));
    assert_eq!(said.len(), 2);
}
