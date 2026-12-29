use super::*;
use crate::made::{Disk, MB};
use crate::text::slashed;

fn now() -> Timestamp {
    "2026-12-01T12:00:00Z".parse().unwrap()
}

fn wants(downloads: Option<&str>) -> Wants {
    let downloads = downloads.map(PathBuf::from);
    Wants { docker: false, downloads, pins: Pins::default(), places: Places::default(), now: now() }
}

fn listed(os: Os, disk: &Disk) -> Vec<Cache> {
    on(os, disk, Path::new("/h"), &wants(None))
}

fn row(disk: &Disk, cache: &Cache) -> Row {
    measured(disk, Os::Mac, cache.clone(), Limits::default(), &mut |_| ControlFlow::Continue(()))
        .unwrap()
}

fn paths(paths: &[&str]) -> Vec<PathBuf> {
    paths.iter().map(PathBuf::from).collect()
}

#[test]
fn only_what_is_there_is_listed_each_with_what_cleans_it() {
    let disk = Disk::default();
    disk.file("/h/Library/Caches/go-build/a", 1)
        .file("/h/.cargo/registry/cache/x.crate", 1)
        .file("/h/.cargo/registry/index/x", 1)
        .file("/h/.gradle/caches/x", 1)
        .file("/h/Library/Developer/Xcode/DerivedData/Shop-a/x", 1)
        .file("/h/Library/Developer/Xcode/DerivedData/.DS_Store", 1)
        .folder("/h/.Trash");
    let caches = listed(Os::Mac, &disk);
    let ids: Vec<&str> = caches.iter().map(|cache| &*cache.id).collect();
    assert_eq!(
        ids,
        ["go-build", "cargo", "gradle", "xcode-derived", "lib-caches", "trash", DOWNLOADS]
    );
    let clean = |id: &str| &caches.iter().find(|cache| cache.id == id).unwrap().clean;
    let go = Clean::Command {
        line: "go clean -cache".to_owned(),
        dry_run: Some("go clean -n -cache".to_owned()),
    };
    assert_eq!(*clean("go-build"), go);
    assert_eq!(*clean("cargo"), Clean::Trash(paths(&["/h/.cargo/registry/cache"])));
    let derived = paths(&["/h/Library/Developer/Xcode/DerivedData/Shop-a"]);
    assert_eq!(*clean("xcode-derived"), Clean::Trash(derived));
    let said = clean("gradle").said(Path::new("/h"), Os::Mac);
    assert_eq!(slashed(&said), "Move ~/.gradle/caches to the Trash");
    assert!(!clean("lib-caches").cleans() && !clean(DOWNLOADS).cleans());
}

/// Each system's list names folders of its own, and none that the rules never
/// let go.
#[test]
fn every_systems_list_holds_against_the_rules() {
    use crate::place::{Facts, Known};
    use crate::reclaim::{Policy, Source};

    let home = if cfg!(windows) { "C:/h" } else { "/h" };
    for os in [Os::Mac, Os::Linux, Os::Windows] {
        let disk = Disk::default();
        let file = |path: &str| {
            disk.file(&format!("{home}/{path}"), 1);
        };
        for tool in tools::TOOLS {
            if let Some(path) = tool.path(os) {
                file(&format!("{path}/cache/x"));
            }
        }
        file(&format!("{}/v3/x", tools::pnpm_store(os)));
        file(&format!("{}/v10/x", tools::pnpm_store(os)));
        file(&format!("{}/node/1/x", tools::mise_installs(os)));
        file(&format!("{}/node/2/x", tools::mise_installs(os)));
        let yarn = [".cache/yarn", "AppData/Local/Yarn/Cache"][usize::from(os == Os::Windows)];
        file(&format!("{yarn}/v6/x"));
        let home = Path::new(home);
        let known = Known::new(&disk, home, []);
        let policy = Policy { os, known: &known, source: &Source::Caches };
        let caches = on(os, &disk, home, &wants(None));
        assert!(caches.len() >= 14, "{os:?}: {}", caches.len());
        for cache in &caches {
            let Clean::Trash(paths) = &cache.clean else { continue };
            for item in items(&disk, paths, now()) {
                let facts = Facts::read(&disk, &item.path, home);
                assert_eq!(policy.refusal(&item, &facts), None, "{os:?} {}", cache.id);
            }
        }
    }
}

#[test]
fn dockers_are_beside_the_tools_on_every_system() {
    let disk = Disk::default();
    disk.file("/h/.gradle/caches/x", 1);
    let caches = catalog(&disk, Path::new("/h"), &Wants { docker: true, ..wants(None) });
    assert_eq!(caches.iter().filter(|cache| cache.clean == Clean::Docker).count(), 4);
    assert!(caches.iter().any(|cache| matches!(cache.clean, Clean::Trash(_))));
}

#[test]
fn pnpms_newest_store_is_pruned_and_the_older_go_to_the_trash() {
    let disk = Disk::default();
    let store = |path: &str| format!("/h/Library/pnpm/store/{path}");
    disk.file(&store("v3/files/one"), 64 * MB);
    disk.file(&store("v10/files/two"), 128 * MB);
    disk.names(&[&store("v10/files/three")], 256 * MB, 1);
    disk.names(&[&store("v11/files/four")], 32 * MB, 1);
    disk.file(&store("v11/index/five"), 16 * MB);
    disk.file(&store("v12-tmp/x"), 1).file(&store("v012/x"), 1).link(&store("v99"));
    let caches = listed(Os::Mac, &disk);
    let [current, old] = &caches[..2] else { panic!() };
    assert_eq!(current.name, "pnpm store (v11)");
    assert_eq!(current.paths, [PathBuf::from(store("v11"))]);
    assert_eq!(old.name, "Old pnpm stores (v3, v10)");
    assert_eq!(old.clean, Clean::Trash(vec![store("v3").into(), store("v10").into()]));
    // What a project links stays on the disk.
    let old = row(&disk, old);
    assert_eq!((old.size, old.could_go()), (Some(448 * MB), Some(192 * MB)));
    assert_eq!(old.size_text(), "448 MB, frees up to 192 MB");
    assert_eq!(row(&disk, current).could_go_text().as_deref(), Some("up to 16 MB"));

    let disk = Disk::default();
    disk.file("/h/Library/pnpm/store/files/one", 1);
    let caches = listed(Os::Mac, &disk);
    assert_eq!((&*caches[0].name, caches[0].paths.len()), ("pnpm store", 1));
    assert!(caches.iter().all(|cache| cache.id != "pnpm-old"));
}

#[test]
fn installers_are_offered_when_the_person_asked_to_look() {
    let disk = Disk::default();
    let day = 24 * 3600;
    for (name, days) in
        [("old.dmg", 31), ("new.dmg", 29), ("Old.ZIP", 400), ("old.txt", 400), (".old.pkg", 400)]
    {
        let path = format!("/h/Downloads/{name}");
        disk.file(&path, MB);
        disk.with(&path, |node| node.look.changed = now().as_second() - days * day);
    }
    disk.folder("/h/Downloads/folder.zip");
    let unread = downloads(Os::Mac, &disk, &wants(None));
    assert!(matches!(unread.clean, Clean::Look(_)) && unread.note.contains("macOS may ask"));
    let read = downloads(Os::Mac, &disk, &wants(Some("/h/Downloads")));
    let old = paths(&["/h/Downloads/Old.ZIP", "/h/Downloads/old.dmg"]);
    assert_eq!(read.clean, Clean::Trash(old));
    assert!(read.is_strong && read.note.starts_with(".dmg .pkg .zip .iso .xip older than"));
    let none = downloads(Os::Linux, &disk, &wants(Some("/nowhere")));
    assert_eq!(none.clean, Clean::Nothing("none older than 30 days".to_owned()));
}

#[test]
fn what_cant_be_read_says_so_and_what_is_gone_is_nothing() {
    let disk = Disk::default();
    disk.file("/h/.gradle/caches/deep/x", 5 * MB).file("/h/.gradle/caches/y", 5 * MB);
    let gradle = listed(Os::Mac, &disk).remove(0);
    disk.with("/h/.gradle/caches/deep", |node| node.trouble = Some(Trouble::Refused));
    let part = row(&disk, &gradle);
    assert_eq!(part.size_text(), "≥ 5 MB (1 folder not readable)");
    assert!(!part.is_whole());
    disk.with("/h/.gradle/caches", |node| node.trouble = Some(Trouble::Refused));
    assert!(row(&disk, &gradle).size_text().starts_with("not readable: macOS’s privacy"));
    disk.remove(Path::new("/h/.gradle"));
    let gone = row(&disk, &gradle);
    assert_eq!((gone.size, gone.could_go()), (Some(0), None));
    assert!(items(&disk, &gradle.paths, now()).is_empty());
}

#[test]
fn the_list_keeps_what_it_knew_until_it_is_measured_again() {
    let disk = Disk::default();
    disk.file("/h/Library/Caches/go-build/a", 7 * MB).file("/h/.gradle/caches/x", 9 * MB);
    let mut wants = wants(None);
    wants.docker = true;
    let caches = || [docker(), on(Os::Mac, &disk, Path::new("/h"), &wants)].concat();
    let mut list = List::default();
    list.list(caches());
    assert_eq!(list.row("docker-images").unwrap().size_text(), "the engine hasn’t answered");
    assert_eq!(list.row("gradle").unwrap().size_text(), "measuring…");
    for cache in caches() {
        if cache.clean != Clean::Docker {
            list.take(row(&disk, &cache));
        }
    }
    assert_eq!(list.could_go().as_deref(), Some("16 MB could go"));
    list.set_docker(Some(Docker { images: 30 * MB, ..Docker::default() }));
    assert_eq!(list.row("docker-images").unwrap().size, Some(30 * MB));
    let names: Vec<&str> = list.suggestions().iter().map(|row| &*row.cache.id).collect();
    assert_eq!(names, ["docker-images", "gradle", "go-build"]);

    // First the dry run, then the command.
    let next = |list: &List| list.row("go-build").unwrap().next_command().unwrap().1;
    assert!(next(&list));
    list.typed("go-build", true);
    assert!(!next(&list));
    let mut source = Cache::new("source:own:a", "A", Vec::new(), Clean::Docker, "");
    source.clean = Clean::Nothing("no".to_owned());
    list.of_source("own", vec![Row::of_size(source, 1)]);
    list.list(caches());
    let gradle = list.row("gradle").unwrap();
    assert_eq!((&gradle.state, gradle.size), (&State::Measuring, Some(9 * MB)));
    assert!(list.row("source:own:a").is_some());
    list.typed("go-build", false);
    assert_eq!(list.row("go-build").unwrap().state, State::RanInTab);
    list.of_source("own", Vec::new());
    assert!(list.row("source:own:a").is_none());
}

#[test]
fn numbers_are_compared_as_numbers() {
    let mut names = ["1.10", "1.9", "1.9.1", "01.9", "2", "1.9-rc", "a", "10"];
    names.sort_by(|one, other| by_number(one, other));
    assert_eq!(names, ["1.9", "01.9", "1.9-rc", "1.9.1", "1.10", "2", "10", "a"]);
}

/// The disks that a test makes have no letters, and a place there isn't whole on Windows.
#[cfg(unix)]
mod moved {
    use overterm_platform::process::Environment;

    use super::*;

    fn told(os: Os, disk: &Disk, told: &[(&str, &str)]) -> Vec<Cache> {
        let home = Path::new("/h");
        let mut environment = Environment::empty();
        for (name, value) in told {
            environment.set(*name, *value);
        }
        on(os, disk, home, &Wants { places: Places::of(os, home, &environment), ..wants(None) })
    }

    fn places(caches: &[Cache]) -> Vec<(&str, &Path)> {
        let of = |cache| -> Option<(&str, &Path)> {
            let cache: &Cache = cache;
            Some((&*cache.id, cache.paths.first()?))
        };
        caches.iter().filter_map(of).collect()
    }

    #[test]
    fn a_cache_is_found_where_its_tool_was_told_to_keep_it() {
        let disk = Disk::default();
        for path in [
            "/x/cache/uv/a",
            "/x/cache/go-build/a",
            "/h/.cache/go-build/a",
            "/x/cache/Homebrew/a",
            "/x/data/mise/installs/node/20.1.0/a",
            "/big/cargo/registry/cache/a",
            "/h/.cargo/registry/cache/a",
            "/big/uv/a",
            "/go/pkg/mod/a",
        ] {
            disk.file(path, 1);
        }
        let environment = [
            ("XDG_CACHE_HOME", "/x/cache"),
            ("XDG_DATA_HOME", "/x/data"),
            ("CARGO_HOME", "/big/cargo"),
            ("UV_CACHE_DIR", "/big/uv"),
            ("GOPATH", "/go:/other"),
            // Not whole, and what the home folder is in.
            ("PIP_CACHE_DIR", "pip"),
            ("GRADLE_USER_HOME", "/"),
        ];
        let caches = told(Os::Linux, &disk, &environment);
        let found = [
            ("uv", "/big/uv"),
            ("go-build", "/x/cache/go-build"),
            ("go-mod", "/go/pkg/mod"),
            ("brew", "/x/cache/Homebrew"),
            ("cargo", "/big/cargo/registry"),
            ("lib-caches", "/x/cache"),
        ];
        assert_eq!(places(&caches)[..6], found.map(|(id, path)| (id, Path::new(path))));
        assert!(caches.iter().any(|it| it.id.contains("mise")));
        let cargo = caches.iter().find(|it| it.id == "cargo").unwrap();
        assert_eq!(cargo.clean, Clean::Trash(paths(&["/big/cargo/registry/cache"])));
        // On a Mac the places are those that were agreed to.
        let found = [("go-build", "/h/Library/Caches/go-build"), ("cargo", "/h/.cargo/registry")];
        disk.file("/h/Library/Caches/go-build/a", 1);
        let caches = told(Os::Mac, &disk, &environment);
        assert_eq!(places(&caches)[..2], found.map(|(id, path)| (id, Path::new(path))));
    }

    /// `PLAYWRIGHT_BROWSERS_PATH=~/work` is somebody's work with browsers in it.
    #[test]
    fn of_a_folder_that_the_person_chose_only_the_browsers_go() {
        let disk = Disk::default();
        disk.file("/w/chromium_headless_shell-1187/a", 1)
            .file("/w/webkit-2215/a", 1)
            .file("/w/notes-2024/a", 1)
            .file("/w/chrome-extension/a", 1)
            .file("/w/firefox-12", 1);
        let caches = told(Os::Linux, &disk, &[("PLAYWRIGHT_BROWSERS_PATH", "/w")]);
        let browsers = ["/w/chromium_headless_shell-1187", "/w/webkit-2215"];
        assert_eq!(caches[0].clean, Clean::Trash(paths(&browsers)));
    }

    /// The command of a later Yarn is the project's that it is typed in.
    #[test]
    fn only_yarn_1s_cache_is_offered() {
        let disk = Disk::default();
        disk.file("/h/.cache/yarn/berry/a", 1);
        assert_eq!(places(&told(Os::Linux, &disk, &[]))[0].0, "lib-caches");
        disk.file("/h/.cache/yarn/v6/a", 1);
        assert_eq!(places(&told(Os::Linux, &disk, &[]))[0].0, "yarn");
    }

    /// Roots link to its files: moved away, they would all have to be made ready again.
    #[test]
    fn terraforms_providers_are_listed_and_never_cleaned() {
        let disk = Disk::default();
        disk.file("/h/.plugins/registry.terraform.io/a", 1);
        for os in [Os::Mac, Os::Linux] {
            let caches = told(os, &disk, &[("TF_PLUGIN_CACHE_DIR", "/h/.plugins")]);
            assert_eq!(places(&caches), [("terraform", Path::new("/h/.plugins"))]);
            assert!(!caches[0].clean.cleans());
        }
        assert!(places(&listed(Os::Mac, &disk)).is_empty());
    }
}
