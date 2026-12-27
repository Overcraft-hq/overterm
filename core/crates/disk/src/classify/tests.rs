use super::*;
use crate::git::tests::Repository;
use crate::made::{Disk, MB, at};
use crate::system::{Computer, Os};
use crate::walk::{self, Limits};

/// A repository that says what it is told to.
#[derive(Default)]
struct Told {
    folders: Option<&'static [&'static str]>,
    tracks: Option<&'static [&'static str]>,
    ignores: Option<&'static [&'static str]>,
}

fn those(said: Option<&'static [&'static str]>, of: &[String]) -> Option<HashSet<String>> {
    said.map(|said| of.iter().filter(|one| said.contains(&one.as_str())).cloned().collect())
}

impl Git for Told {
    fn folders(&self, _: &Path) -> Option<HashSet<String>> {
        self.folders.map(|said| said.iter().map(|&one| one.to_owned()).collect())
    }

    fn tracks_in(&self, _: &Path, folders: &[String]) -> Option<HashSet<String>> {
        those(self.tracks, folders)
    }

    fn ignores(&self, _: &Path, folders: &[String]) -> Option<HashSet<String>> {
        those(self.ignores, folders)
    }
}

fn scanned(files: &dyn Files, root: &Path) -> Scan {
    let mut going = |_| ControlFlow::Continue(());
    walk::scan(files, Os::HERE, root, &[], Limits::CHECKOUT, &mut going).unwrap()
}

fn shop() -> Disk {
    let disk = Disk::default();
    for file in [
        "node_modules/a/x",
        "dist/x",
        "build/x",
        "src/x",
        "src/node_modules/x",
        ".git/x",
        ".claude/tool/node_modules/x",
        "infra/.terraform/providers/x",
        "infra/.terraform/other/x",
        "tagged/x",
        "crates/target/x",
    ] {
        disk.file(&format!("/w/shop/{file}"), 2 * MB);
    }
    for marker in ["package.json", "infra/main.tf", "tagged/CACHEDIR.TAG", "src/Cargo.toml"] {
        disk.file(&format!("/w/shop/{marker}"), 1);
    }
    disk
}

const GIT: Told = Told {
    folders: Some(&["src", "infra", "build"]),
    tracks: Some(&["build"]),
    ignores: Some(&["node_modules", "dist", "build", "infra/.terraform/providers", "tagged"]),
};

#[test]
fn the_folders_of_a_checkout_by_their_rules_and_git() {
    let disk = shop();
    let mut scan = scanned(&disk, Path::new("/w/shop"));
    let classes = classify(&disk, &GIT, &scan, Path::new("/w/shop"));
    assert!(classes.is_read);
    let mut found: Vec<(&str, Class)> = classes
        .by_path
        .iter()
        .map(|(path, class)| (path.strip_prefix("/w/shop").unwrap().to_str().unwrap(), *class))
        .collect();
    found.sort_unstable();
    let sep = |path: &str| path.replace('/', std::path::MAIN_SEPARATOR_STR);
    let expected = [
        (".claude", Class::State),
        (".git", Class::State),
        ("build", Class::Source),
        ("dist", Class::Build),
        ("infra/.terraform", Class::State),
        ("infra/.terraform/providers", Class::Dependencies),
        ("node_modules", Class::Dependencies),
        ("tagged", Class::Cache),
    ];
    let expected: Vec<(String, Class)> =
        expected.into_iter().map(|(path, class)| (sep(path), class)).collect();
    let found: Vec<(String, Class)> =
        found.into_iter().map(|(path, class)| (sep(path), class)).collect();
    assert_eq!(found, expected);
    assert_eq!(classes.comes_back[Path::new("/w/shop/dist")], "a build");
    assert!(classes.tracks(Path::new("/w/shop/src")) && classes.tracks(Path::new("/w/shop")));
    assert!(!classes.tracks(Path::new("/w/shop/dist")));
    classes.lay_over(&mut scan);
    let class = |path: &str| scan.folder(Path::new(path)).unwrap().class;
    assert_eq!(class("/w/shop/dist"), Some(Class::Build));
    assert_eq!(class("/w/shop/src"), None);
}

#[test]
fn without_gits_answer_nothing_goes_by_a_rule() {
    let disk = shop();
    let top = &*at("/w/shop");
    let scan = scanned(&disk, top);
    let nothing = classify(&disk, &Told::default(), &scan, top);
    assert_eq!(nothing, Classes::default());
    for git in [Told { tracks: None, ..GIT }, Told { ignores: None, ..GIT }] {
        let classes = classify(&disk, &git, &scan, top);
        assert_eq!(classes.of(&top.join("dist")), None);
        assert_eq!(classes.of(&top.join(".git")), Some(Class::State));
        let why = class_now(&disk, &git, &top.join("node_modules"), top).unwrap_err();
        assert_eq!(
            why,
            "git couldn’t say whether it tracks anything in “node_modules” just now: try again."
        );
    }
}

#[test]
fn a_folder_is_classed_again_as_it_is_now() {
    let disk = shop();
    let top = &*at("/w/shop");
    let now = |path: &str| class_now(&disk, &GIT, &top.join(path), top).map(|now| now.class);
    assert_eq!(now("node_modules"), Ok(Class::Dependencies));
    assert_eq!(now("dist"), Ok(Class::Build));
    assert_eq!(now("build"), Ok(Class::Source), "something in it was committed");
    assert_eq!(now("src"), Ok(Class::NotRecognised));
    assert_eq!(now(".claude"), Ok(Class::State));
    assert_eq!(now(".claude/tool/node_modules"), Ok(Class::State));
    assert_eq!(now("infra/.terraform/providers"), Ok(Class::Dependencies));
    let outside = Err("It is not inside the checkout it was listed in.".to_owned());
    assert_eq!(now(""), outside);
    assert_eq!(now("../shop2/dist"), outside);
    assert_eq!(now("dist/../../other/dist"), outside);
    disk.file("/w/shop/vendor/lib/.git", 1).folder("/w/shop/vendor/lib/node_modules");
    assert_eq!(
        now("vendor/lib/node_modules").unwrap_err(),
        "It is inside “lib”, another repository: its own git decides what is in it."
    );
    // Its marker went.
    disk.remove(&top.join("package.json"));
    assert_eq!(now("dist"), Ok(Class::NotRecognised));
}

/// The checkout is known by a tab's folder, and the scan went another way.
#[test]
fn a_folder_is_in_its_checkout_however_the_two_are_written() {
    let disk = shop();
    disk.way("/SHORT~1/shop", "/w/shop").way("/w/link", "/w/shop/src");
    let now = |path: &str, checkout: &str| {
        class_now(&disk, &GIT, &at(path), &at(checkout)).map(|now| now.class)
    };
    for path in ["/w/shop/dist", "/SHORT~1/shop/dist"] {
        for checkout in ["/w/shop", "/SHORT~1/shop"] {
            assert_eq!(now(path, checkout), Ok(Class::Build), "{path} in {checkout}");
        }
    }
    assert!(now("/SHORT~1/shop", "/w/shop").is_err(), "it is the checkout");
    assert!(now("/w/shop/dist", "/w/gone").is_err() && now("/w/gone/dist", "/w/shop").is_err());
    // Its own path would be `src/node_modules` to Git, and that is what counts.
    assert_eq!(now("/w/link/node_modules", "/w/shop"), Ok(Class::NotRecognised));
}

#[test]
fn a_marker_above_counts_up_to_the_checkouts_top_only() {
    let disk = Disk::default();
    disk.file("/w/pyproject.toml", 1).file("/w/app/a/b/__pycache__/x", 1);
    let git = Told { ignores: Some(&["a/b/__pycache__"]), ..GIT };
    let class =
        || class_now(&disk, &git, &at("/w/app/a/b/__pycache__"), &at("/w/app")).unwrap().class;
    assert_eq!(class(), Class::NotRecognised);
    disk.file("/w/app/setup.py", 1);
    assert_eq!(class(), Class::Build);
}

#[test]
fn a_repository_inside_a_folder_is_found_and_named() {
    let disk = Disk::default();
    disk.file("/m/a/x", 1).folder("/m/b/dep/.git").file("/m/b/dep/.git/.git", 1);
    let find = |bounds| repositories_inside(&disk, Path::new("/m"), bounds);
    let all = find(Bounds::default());
    assert_eq!(all, Inside { found: vec!["b/dep".to_owned()], is_complete: true });
    assert!(!find(Bounds { entries: 1, ..Bounds::default() }).is_complete);
    assert!(!find(Bounds { time: Duration::ZERO, ..Bounds::default() }).is_complete);
    disk.file("/m/.GIT", 1);
    assert_eq!(find(Bounds { found: 1, ..Bounds::default() }).found, ["."]);
}

#[test]
fn what_cant_be_looked_through_may_hold_a_repository() {
    for trouble in [Trouble::Refused, Trouble::InTheCloud] {
        let disk = Disk::default();
        disk.file("/m/a/x", 1).with("/m/a", |node| node.trouble = Some(trouble));
        let found = repositories_inside(&disk, Path::new("/m"), Bounds::default());
        assert_eq!(found, Inside { found: vec![], is_complete: false });
    }
    let disk = Disk::default();
    disk.folder("/m/a").with("/m/a", |node| node.trouble = Some(Trouble::Gone));
    assert!(repositories_inside(&disk, Path::new("/m"), Bounds::default()).is_complete);
    assert!(!repositories_inside(&disk, Path::new("/gone"), Bounds::default()).is_complete);
}

#[test]
fn a_repository_as_it_is_on_the_disk() {
    let one = Repository::new(&["package.json", "src/x", ".gitignore: dist\nnode_modules\n"]);
    for file in ["dist/x", "node_modules/dep/x"] {
        one.write(file);
    }
    let top = Computer.real(one.path()).unwrap();
    let now = |path: &str| class_now(&Computer, one.asked(), &top.join(path), &top).unwrap().class;
    assert_eq!(now("node_modules"), Class::Dependencies);
    assert_eq!(now("dist"), Class::Build);
    one.git(&["add", "--force", "dist/x"]);
    assert_eq!(now("dist"), Class::Source, "Git tracks something in it since");
    one.git_in(&top.join("node_modules/dep"), &["init", "--quiet"]);
    let inside = repositories_inside(&Computer, &top.join("node_modules"), Bounds::default());
    assert_eq!(inside, Inside { found: vec!["dep".to_owned()], is_complete: true });
}
