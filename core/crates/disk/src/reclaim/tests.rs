use super::*;
use crate::made::at;
use crate::place::Above;
use crate::system::Look;

fn now() -> Timestamp {
    "2026-12-01T12:00:00Z".parse().unwrap()
}

fn item(path: &str) -> Item {
    Item::new(at(path), Identity::new(1, 9), now())
}

fn facts(path: &str, what: &str) -> Facts {
    let kind = match what {
        "file" => Kind::File,
        "link" => Kind::Link,
        _ => Kind::Folder,
    };
    let look = Look {
        kind,
        identity: Identity::new(if what == "elsewhere" { 2 } else { 1 }, 9),
        size: 0,
        names: Some(1),
        changed: 0,
        is_in_the_cloud: false,
    };
    let path = at(path);
    let above = path.ancestors().skip(1).filter(|folder| folder.parent().is_some());
    let above = above.map(|path| Above { path: path.to_owned(), identity: None, has_git: false });
    Facts {
        look: (what != "gone").then_some(look),
        is_mount: what == "mount",
        has_git: what == "git",
        is_package: what == "package",
        folder: path.parent().filter(|_| what != "lost").map(Path::to_owned),
        folder_identity: None,
        above: above.collect(),
    }
}

fn known(checkouts: &[&str]) -> Known {
    let nothing = crate::made::Disk::default();
    Known::new(&nothing, &at("/h"), checkouts.iter().map(|path| at(path)))
}

fn scan_of(root: &str) -> Source {
    Source::Folders { root: at(root), volume: Some(1), is_partial: false }
}

#[test]
fn what_may_go_and_what_may_not() {
    let known = known(&["/h/code/shop", "/h/w/deep/api"]);
    let mut count = 0;
    for line in include_str!("../../tests/data/reclaim.txt").lines() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = line.split('|').map(str::trim).collect();
        let [system, path, what, class, expected] = parts[..] else { panic!("{line}") };
        let mut item = item(path);
        let class_of = |key: &str| match key {
            "-" => None,
            "none" => Some(Class::NotRecognised),
            key => Some(Class::from_key(key).unwrap_or_else(|| panic!("{line}"))),
        };
        item.is_ruled = !class.starts_with("in ");
        item.class = match class {
            "cache list" => None,
            class => class_of(class.trim_start_matches("in ")),
        };
        // Outside the home a scan of the root lists it.
        let root = if path.starts_with("/h") || path == "/other/big" { "/h" } else { "/" };
        let source = if class == "cache list" { Source::Caches } else { scan_of(root) };
        let systems = match system {
            "mac" => vec![Os::Mac],
            "linux" => vec![Os::Linux],
            "windows" => vec![Os::Windows],
            _ => vec![Os::Mac, Os::Linux, Os::Windows],
        };
        for os in systems {
            let policy = Policy { os, known: &known, source: &source };
            let said = policy.refusal(&item, &facts(path, what));
            let said = said.as_deref().unwrap_or("offered");
            assert!(said.contains(expected), "{line}\n{os:?}: {said}");
            count += 1;
        }
    }
    assert!(count > 90, "{count}");
}

/// The scan is of a folder that leads to another place, or has a short name.
#[test]
fn a_folder_of_the_systems_or_the_homes_is_one_by_every_name() {
    let known = known(&[]);
    let source = scan_of("/way");
    for (os, really_in, name, expected) in [
        (Os::Windows, "/Windows", "Temp", "Windows’s own"),
        (Os::Windows, "/Program Files", "App", "Windows’s own"),
        (Os::Windows, "/h/AppData/Local", "App", "apps keep their state there"),
        (Os::Linux, "/usr", "share", "Linux’s own"),
        (Os::Linux, "/h/.config", "app", "apps keep their state there"),
        (Os::Mac, "/Volumes", "Backup", "is a volume"),
        (Os::Mac, "/h/Library", "Mail", "apps keep their state there"),
        (Os::HERE, "/h", "Music", "home folder’s own"),
        (Os::HERE, "/", "h", "Your home folder"),
        (Os::HERE, "/h/work", "big", "offered"),
    ] {
        let path = format!("/way/{name}");
        let facts = Facts { folder: Some(at(really_in)), ..facts(&path, "folder") };
        let policy = Policy { os, known: &known, source: &source };
        let said = policy.refusal(&item(&path), &facts);
        let said = said.as_deref().unwrap_or("offered");
        assert!(said.contains(expected), "{really_in}/{name} on {os:?}: {said}");
    }
}

#[test]
fn a_scan_that_wasnt_whole_offers_nothing() {
    let known = known(&[]);
    let mut big = item("/h/work/big");
    let mut source = scan_of("/h");
    let said = |item: &Item, source: &Source| {
        let policy = Policy { os: Os::HERE, known: &known, source };
        policy.refusal(item, &facts("/h/work/big", "folder"))
    };
    assert_eq!(said(&big, &source), None);
    big.is_unread = true;
    assert!(said(&big, &source).unwrap().contains("Not all of “big” was read"));
    source = Source::Folders { root: at("/h"), volume: None, is_partial: true };
    assert!(said(&big, &source).unwrap().contains("stopped at its bound"));
}

#[test]
fn a_path_that_goes_back_is_refused() {
    let known = known(&[]);
    let source = scan_of("/h");
    let policy = Policy { os: Os::HERE, known: &known, source: &source };
    let back = item("/h/work/../work/big");
    assert!(policy.refusal(&back, &facts("/h/work/big", "folder")).unwrap().contains("plain path"));
}

#[test]
fn only_build_output_is_deleted_for_good() {
    let known = known(&["/h/code/shop"]);
    let source = scan_of("/h");
    let said = |path: &str, class, source: &Source| {
        let mut item = item(path);
        (item.class, item.is_ruled) = (Some(class), true);
        let policy = Policy { os: Os::Mac, known: &known, source };
        policy.delete_refusal(&item, &facts(path, "folder")).unwrap_or_default()
    };
    assert_eq!(said("/h/code/shop/dist", Class::Build, &source), "");
    let deps = said("/h/code/shop/node_modules", Class::Dependencies, &source);
    assert!(deps.contains("only with the network"), "{deps}");
    let outside = said("/h/work/target", Class::Build, &source);
    assert!(outside.contains("Only build output inside a checkout"), "{outside}");
    assert!(said("/h/x/caches", Class::Build, &Source::Caches).contains("Only build output"));
    assert!(said("/h/code/shop/src", Class::Source, &source).contains("Git tracks files"));
}

#[test]
fn what_runs_mounts_or_writes_keeps_it_there_and_so_does_not_knowing() {
    let quiet = Live::quiet(now());
    let said = |live: Live| live_refusal("dist", Some(&live)).unwrap_or_default();
    assert_eq!(said(quiet.clone()), "");
    assert!(live_refusal("dist", None).unwrap().contains("couldn’t be read in time"));
    assert!(said(Live { processes: None, ..quiet.clone() }).contains("couldn’t be read"));
    let run = |count: usize| {
        let processes = (0..count).map(|number| format!("node (pid {number})")).collect();
        said(Live { processes: Some(processes), ..quiet.clone() })
    };
    assert!(run(1).contains("1 process runs in it — node (pid 0). Show in Activity"));
    assert!(run(4).contains("4 processes run in it — node (pid 0), node (pid 1), node (pid 2), …"));
    let mounted = said(Live { mounted_by: vec!["web-1".to_owned()], ..quiet.clone() });
    assert!(mounted.contains("A container mounts “dist”: web-1"));
    let unknown = Some("Docker is still connecting".to_owned());
    assert!(said(Live { mounts_unknown: unknown, ..quiet.clone() }).contains("isn’t known"));
    let writes = Some("an apply of “prod”".to_owned());
    assert!(said(Live { writes, ..quiet }).contains("A terraform write runs in its checkout (an"));
}

#[test]
fn a_repository_inside_keeps_it_there_and_so_does_one_that_may_be() {
    let said = |found: &[&str], is_complete| {
        let found = found.iter().map(|path| (*path).to_owned()).collect();
        repository_refusal("deps", &Inside { found, is_complete }, Os::Mac).unwrap_or_default()
    };
    assert_eq!(said(&[], true), "");
    assert!(said(&["a"], true).contains("holds a git repository — a — its history"));
    assert!(said(&["a", "b", "c"], false).contains("— a and 2 more —"));
    assert!(said(&[], false).contains("couldn’t be looked through whole"));
}

#[test]
fn a_name_or_a_number_is_typed_where_it_matters() {
    let (none, shop) = (&known(&[]), &known(&["/h/code/shop"]));
    let api = &known(&["/h/code/api"]);
    let known = known(&["/h/code/shop", "/h/code/api"]);
    let source = scan_of("/h");
    let of = |path: &str, class, size| {
        let item = Item { class: Some(class), size: Some(size), ..item(path) };
        let place = known.place(&item.path, &facts(path, "folder"));
        (item, place)
    };
    let typed = |items: &[(Item, Place)], tabs, production| {
        Policy { os: Os::Mac, known: &known, source: &source }.typed(items, tabs, production)
    };
    let deps = of("/h/code/shop/node_modules", Class::Dependencies, 10);
    let build = of("/h/code/shop/dist", Class::Build, 10);
    let other = of("/h/code/api/target", Class::Build, 10);
    let says = |text: &str| Some(text.to_owned());
    assert_eq!(typed(std::slice::from_ref(&build), shop, none), None);
    assert_eq!(typed(std::slice::from_ref(&deps), shop, none), says("shop"));
    assert_eq!(typed(std::slice::from_ref(&deps), none, none), None);
    assert_eq!(typed(std::slice::from_ref(&other), none, api), says("api"));
    assert_eq!(typed(&[build, other], none, api), says("2 folders"));
    let many = vec![deps; 11];
    assert_eq!(typed(&many, none, none), says("11 folders"));
    assert_eq!(typed(&many[1..], none, none), None);
    let mut big = of("/h/work/big", Class::NotRecognised, NAME_TYPED_FROM);
    assert_eq!(typed(std::slice::from_ref(&big), none, none), says("big"));
    big.0.size = Some(NAME_TYPED_FROM - 1);
    assert_eq!(typed(std::slice::from_ref(&big), none, none), None);
    big.0.size = None;
    assert_eq!(typed(&[big], none, none), says("big"), "not known: it may be large");
}

#[test]
fn a_reading_of_the_future_is_old() {
    let limit = LISTED_FOR;
    let ago = |seconds| now() - SignedDuration::from_secs(seconds);
    let fresh = [0, 600, 601, -1, -2].map(|age| is_fresh(ago(age), now(), limit));
    assert_eq!(fresh, [true, true, false, true, false]);
}
