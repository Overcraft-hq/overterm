use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use proptest::prelude::*;

use crate::disk::{Entry, Listing};
use crate::tree::Tree;

/// A disk that is a list of files; a name that ends in a slash is a folder.
#[derive(Clone, Default)]
struct Desk(BTreeMap<PathBuf, bool>);

impl Desk {
    fn new(names: &[&str]) -> Self {
        let mut desk = Self::default();
        names.iter().for_each(|it| desk.add(it));
        desk
    }

    fn add(&mut self, name: &str) {
        let path = Path::new("/top").join(name.trim_end_matches('/'));
        for above in path.ancestors().skip(1).take_while(|it| *it != Path::new("/")) {
            self.0.insert(above.to_owned(), true);
        }
        self.0.entry(path).or_insert(name.ends_with('/'));
    }

    fn remove(&mut self, name: &str) {
        let gone = Path::new("/top").join(name);
        self.0.retain(|it, _| !it.starts_with(&gone));
    }

    fn list(&self, folder: &Path) -> Listing {
        let here = |it: &(&PathBuf, &bool)| it.0.parent() == Some(folder);
        let mut entries: Vec<Entry> = self
            .0
            .iter()
            .filter(here)
            .map(|(path, is_folder)| Entry {
                file: path.file_name().unwrap().to_owned(),
                name: path.file_name().unwrap().to_string_lossy().into(),
                is_folder: *is_folder,
                link: None,
            })
            .collect();
        entries.sort_by_key(|it| (!it.is_folder, it.name.clone()));
        let is_there = self.0.get(folder) == Some(&true);
        let entries = if is_there { Ok(entries) } else { Err("It isn't there.".into()) };
        Listing { folder: folder.to_owned(), entries }
    }

    /// Answers all that the tree asks.
    fn serve(&self, tree: &mut Tree) {
        for _ in 0..100 {
            let mut wanted = tree.missing();
            wanted.extend(tree.stale());
            if wanted.is_empty() {
                return;
            }
            for folder in wanted {
                tree.listed(self.list(&folder));
            }
        }
        panic!("it asks and asks");
    }
}

fn open(desk: &Desk, root: &str) -> Tree {
    let mut tree = Tree::default();
    tree.set_root(Some(root.into()));
    desk.serve(&mut tree);
    tree
}

/// The rows as they look: indented, open folders with a minus.
fn seen(tree: &Tree) -> Vec<String> {
    let row = |it: &crate::tree::Row| {
        let mark = match (it.entry().is_folder, it.is_open) {
            (true, true) => "-",
            (true, false) => "+",
            _ => "",
        };
        format!("{}{mark}{}", " ".repeat(it.depth), it.entry().name)
    };
    tree.rows().iter().map(row).collect()
}

fn selected(tree: &Tree) -> String {
    let below = tree.selection().map(|it| it.strip_prefix("/top").unwrap());
    // With one slash on every system.
    let names = below.into_iter().flatten().map(|it| it.to_string_lossy());
    names.collect::<Vec<_>>().join("/")
}

fn toggle(tree: &mut Tree, desk: &Desk, folder: &str) {
    tree.toggle(&Path::new("/top").join(folder));
    desk.serve(tree);
}

#[test]
fn folders_open_and_close_where_they_are() {
    let desk = Desk::new(&["src/deep/x", "src/main", "empty/", "readme"]);
    let mut tree = Tree::default();
    tree.set_root(Some("/top".into()));
    assert_eq!((tree.missing(), tree.is_read()), (vec!["/top".into()], false));
    desk.serve(&mut tree);
    assert_eq!(seen(&tree), ["+empty", "+src", "readme"]);
    tree.toggle(Path::new("/top/src"));
    // Only what is open is read.
    assert_eq!(tree.missing(), [PathBuf::from("/top/src")]);
    desk.serve(&mut tree);
    assert_eq!(seen(&tree), ["+empty", "-src", " +deep", " main", "readme"]);
    toggle(&mut tree, &desk, "src/deep");
    toggle(&mut tree, &desk, "src");
    assert_eq!(seen(&tree), ["+empty", "+src", "readme"]);
    // It opens as it was, and nothing is read again.
    tree.toggle(Path::new("/top/src"));
    assert!(tree.missing().is_empty());
    assert_eq!(seen(&tree), ["+empty", "-src", " -deep", "  x", " main", "readme"]);
    tree.close_all();
    assert_eq!(seen(&tree), ["+empty", "+src", "readme"]);
}

#[test]
fn each_checkout_is_as_it_was_left() {
    let desk = Desk::new(&["one/src/x", "two/lib/y"]);
    let mut tree = open(&desk, "/top/one");
    toggle(&mut tree, &desk, "one/src");
    tree.set_root(Some("/top/two".into()));
    assert!(tree.rows().is_empty());
    desk.serve(&mut tree);
    assert_eq!(seen(&tree), ["+lib"]);
    tree.set_root(Some("/top/one".into()));
    desk.serve(&mut tree);
    assert_eq!(seen(&tree), ["-src", " x"]);
    tree.set_root(None);
    assert!(tree.rows().is_empty() && tree.missing().is_empty());
}

#[test]
fn a_change_is_read_only_where_it_shows() {
    let mut desk = Desk::new(&["src/a", "lib/b", "never/c"]);
    let mut tree = open(&desk, "/top");
    toggle(&mut tree, &desk, "src");
    toggle(&mut tree, &desk, "lib");
    toggle(&mut tree, &desk, "lib");
    for folder in ["/top/never", "/top/.git", "/elsewhere"] {
        tree.changed(Path::new(folder));
    }
    assert!(tree.stale().is_empty());
    // The one that was closed is read as it opens.
    desk.add("lib/new");
    tree.changed(Path::new("/top/lib"));
    assert!(tree.stale().is_empty());
    toggle(&mut tree, &desk, "lib");
    assert_eq!(seen(&tree), ["-lib", " b", " new", "+never", "-src", " a"]);
    desk.add("src/new");
    tree.changed(Path::new("/top/src"));
    assert_eq!(tree.stale(), [PathBuf::from("/top/src")]);
    assert!(tree.listed(desk.list(Path::new("/top/src"))));
    assert!(seen(&tree).contains(&" new".to_owned()));
    // The same again is nothing to draw.
    assert!(!tree.listed(desk.list(Path::new("/top/src"))));
    // One that changed, and was closed before it was read again, or while it
    // was: it isn't what it was once it opens.
    for name in ["src/newer", "src/newest"] {
        desk.add(name);
        tree.changed(Path::new("/top/src"));
        let read = if name.ends_with("st") { tree.stale() } else { Vec::new() };
        tree.toggle(Path::new("/top/src"));
        for folder in &read {
            tree.listed(desk.list(folder));
        }
        assert!(tree.stale().is_empty());
        toggle(&mut tree, &desk, "src");
        assert!(seen(&tree).contains(&name.replace("src/", " ")), "{name}");
    }
    tree.toggle(Path::new("/top/src"));
    assert!(!tree.listed(desk.list(Path::new("/top/src/deep"))));
}

#[test]
fn a_folder_that_went_is_closed_when_it_comes_back() {
    let mut desk = Desk::new(&["src/deep/x", "readme"]);
    let mut tree = open(&desk, "/top");
    toggle(&mut tree, &desk, "src");
    toggle(&mut tree, &desk, "src/deep");
    desk.remove("src");
    tree.changed(Path::new("/top"));
    desk.serve(&mut tree);
    assert_eq!(seen(&tree), ["readme"]);
    desk.add("src/deep/x");
    tree.changed(Path::new("/top"));
    desk.serve(&mut tree);
    assert_eq!(seen(&tree), ["+src", "readme"]);
    // The root itself.
    desk.remove("");
    tree.all_changed();
    desk.serve(&mut tree);
    assert_eq!((seen(&tree).len(), tree.failure()), (0, Some("It isn't there.")));
}

#[test]
fn the_keys_walk_and_fold_it() {
    let desk = Desk::new(&["src/a", "src/b", "readme"]);
    let mut tree = open(&desk, "/top");
    let step = |tree: &mut Tree, by| {
        tree.step(by);
        selected(tree)
    };
    assert_eq!(step(&mut tree, -1), "readme");
    tree.select("/nowhere".into());
    assert_eq!(step(&mut tree, 1), "src");
    assert_eq!(step(&mut tree, -1), "src");
    tree.step_in();
    desk.serve(&mut tree);
    assert_eq!((selected(&tree).as_str(), tree.rows().len()), ("src", 4));
    tree.step_in();
    assert_eq!(selected(&tree), "src/a");
    tree.step_in();
    assert_eq!(step(&mut tree, 1), "src/b");
    assert_eq!(step(&mut tree, 99), "readme");
    assert_eq!(step(&mut tree, -2), "src/a");
    tree.step_out();
    assert_eq!((selected(&tree).as_str(), tree.rows().len()), ("src", 4));
    tree.step_out();
    assert_eq!((selected(&tree).as_str(), tree.rows().len()), ("src", 2));
    tree.step_out();
    assert_eq!(selected(&tree), "src");
}

/// The one that came in its place is selected, so that the keys go on.
#[test]
fn a_selected_file_that_goes_leaves_its_place() {
    let mut desk = Desk::new(&["a", "b", "c"]);
    let mut tree = open(&desk, "/top");
    for (gone, next) in [("b", "c"), ("c", "a"), ("a", "")] {
        tree.select(Path::new("/top").join(gone));
        desk.remove(gone);
        tree.changed(Path::new("/top"));
        desk.serve(&mut tree);
        assert_eq!(selected(&tree), if next.is_empty() { gone } else { next });
        assert_eq!(tree.selected().is_none(), next.is_empty());
    }
}

#[test]
fn a_file_is_shown_as_soon_as_it_is_read() {
    let mut desk = Desk::new(&["a/b/c/file", "a/other", "z"]);
    let mut tree = Tree::default();
    tree.set_root(Some("/top".into()));
    assert!(!tree.reveal(Path::new("/top/a/b/c/file")));
    desk.serve(&mut tree);
    assert_eq!(selected(&tree), "a/b/c/file");
    assert_eq!(seen(&tree), ["-a", " -b", "  -c", "   file", " other", "z"]);
    // Something else chosen meanwhile stays.
    tree.close_all();
    tree.toggle(Path::new("/top/a"));
    tree.reveal(Path::new("/top/a/other"));
    tree.select("/top/z".into());
    desk.serve(&mut tree);
    assert_eq!(selected(&tree), "z");
    for elsewhere in ["/top", "/elsewhere/x", "/top/a/nowhere/x", "/top/z/x", "/top/.git/x"] {
        tree.reveal(Path::new(elsewhere));
        desk.serve(&mut tree);
        assert_eq!(selected(&tree), "z", "{elsewhere}");
    }
    // One that was made a moment ago isn't in what was read.
    desk.add("a/new");
    tree.changed(Path::new("/top/a"));
    tree.reveal(Path::new("/top/a/new"));
    desk.serve(&mut tree);
    assert_eq!(selected(&tree), "a/new");
    desk.add("a/newer");
    tree.changed(Path::new("/top/a"));
    let read = tree.stale();
    tree.reveal(Path::new("/top/a/newer"));
    for folder in &read {
        tree.listed(desk.list(folder));
    }
    assert_eq!(selected(&tree), "a/newer");
}

#[derive(Clone, Debug)]
enum Step {
    Add(usize),
    Remove(usize),
    Toggle(usize),
    Walk(isize),
    In,
    Out,
    Reveal(usize),
    CloseAll,
    /// The disk answers.
    Serve,
}

const NAMES: [&str; 9] = ["a/", "a/b/", "a/b/c", "a/b/d/", "a/b/d/e", "f/", "f/g", "h", "a/i"];

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        3 => (0..NAMES.len()).prop_map(Step::Add),
        2 => (0..NAMES.len()).prop_map(Step::Remove),
        4 => (0..NAMES.len()).prop_map(Step::Toggle),
        2 => (-3isize..4).prop_map(Step::Walk),
        1 => Just(Step::In),
        1 => Just(Step::Out),
        2 => (0..NAMES.len()).prop_map(Step::Reveal),
        1 => Just(Step::CloseAll),
        4 => Just(Step::Serve),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    /// Whatever happens in whatever order, once the disk has answered the tree
    /// is what the disk holds, below the folders that are open.
    #[test]
    fn it_ends_as_the_disk_is(steps in prop::collection::vec(step(), 1..60)) {
        let mut desk = Desk::new(&["a/b/c", "h"]);
        let mut tree = open(&desk, "/top");
        let path = |at: usize| Path::new("/top").join(NAMES[at].trim_end_matches('/'));
        for step in steps {
            match step {
                Step::Add(at) | Step::Remove(at) => {
                    let before = desk.clone();
                    match step {
                        Step::Add(_) => desk.add(NAMES[at]),
                        _ => desk.remove(NAMES[at].trim_end_matches('/')),
                    }
                    // As a watcher tells: the folders something came to or
                    // went from.
                    let others = before.0.keys().chain(desk.0.keys());
                    let changed: Vec<_> = others
                        .filter(|it| before.0.get(*it) != desk.0.get(*it))
                        .filter_map(|it| it.parent().map(Path::to_owned))
                        .collect();
                    changed.iter().for_each(|it| tree.changed(it));
                }
                Step::Toggle(at) => {
                    if tree.rows().iter().any(|it| it.path() == path(at) && it.entry().is_folder) {
                        tree.toggle(&path(at));
                    }
                }
                Step::Walk(by) => tree.step(by),
                Step::In => tree.step_in(),
                Step::Out => tree.step_out(),
                Step::Reveal(at) => {
                    tree.reveal(&path(at));
                }
                Step::CloseAll => tree.close_all(),
                Step::Serve => desk.serve(&mut tree),
            }
        }
        desk.serve(&mut tree);
        let mut at = 0;
        let mut folders = vec![(PathBuf::from("/top"), 0)];
        while let Some((folder, depth)) = folders.pop() {
            // What is below an open folder comes right after it.
            for entry in desk.list(&folder).entries.unwrap() {
                let found = tree.rows().iter().position(|it| it.path() == folder.join(&entry.file));
                let row = &tree.rows()[found.expect("a row for what is there")];
                prop_assert_eq!((row.entry(), row.depth), (&entry, depth));
                at += 1;
                if row.is_open {
                    folders.push((row.path(), depth + 1));
                }
            }
        }
        prop_assert_eq!(at, tree.rows().len());
        for (index, row) in tree.rows().iter().enumerate().filter(|(_, it)| it.depth > 0) {
            let above = tree.rows()[..index].iter().rfind(|it| it.depth < row.depth).unwrap();
            prop_assert_eq!(above.path(), row.folder().to_owned());
        }
    }
}
