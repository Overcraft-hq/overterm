//! Nobody but a person changes a cluster: a yes is made in one place, by the answer to a
//! question. What serves agents makes none.

use std::path::{Path, PathBuf};

fn sources(folder: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).unwrap().flatten() {
        let (path, name) = (entry.path(), entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            if name != "target" && name != "tests" {
                sources(&path, found);
            }
        } else if path.extension().is_some_and(|it| it == "rs") && name != "tests.rs" {
            found.push(path);
        }
    }
}

#[test]
fn a_yes_is_made_in_one_place() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(3).unwrap();
    let mut all = Vec::new();
    for folder in ["core/crates", "desktop/crates"] {
        sources(&root.join(folder), &mut all);
    }
    assert!(all.len() > 100, "{} files", all.len());
    let uses = |word: &str| -> Vec<String> {
        let found = all.iter().filter_map(|path| {
            let text = std::fs::read_to_string(path).unwrap();
            let path = path.strip_prefix(root).unwrap();
            let path = path.components().map(|it| it.as_os_str().to_string_lossy());
            let path = path.collect::<Vec<_>>().join("/");
            let lines = text.lines().filter(|line| !line.trim_start().starts_with("//"));
            let count = lines.filter(|line| line.contains(word)).count();
            (count > 0).then(|| format!("{path}: {count}"))
        });
        let mut found: Vec<_> = found.collect();
        found.sort();
        found
    };
    // Where it is said what it is, and where a person answers.
    let page = "desktop/crates/kubernetes/src/changing.rs: 1";
    assert_eq!(uses("person_said_yes("), ["core/crates/kube/src/change.rs: 1", page]);
    // Asked for by the page alone, and not by what serves agents.
    let asks = |ways: &str, page: &str| {
        [
            format!("core/crates/kube/src/ways/{ways}"),
            format!("desktop/crates/kubernetes/src/{page}"),
        ]
    };
    assert_eq!(uses("asks_of_several("), asks("changes.rs: 1", "changing.rs: 1"));
    assert_eq!(uses("asks_to_resize("), asks("resizing.rs: 1", "resizing.rs: 1"));
    assert_eq!(uses("tries_new("), asks("written.rs: 1", "editing.rs: 1"));
    assert_eq!(uses("asks_among("), asks("changes.rs: 2", "changing.rs: 1"));
    // What another program does in a terminal: the same, and a line to type is given for a yes
    // and for nothing else.
    assert_eq!(uses("person_agreed("), ["core/crates/kube/src/tab.rs: 1", page]);
    assert_eq!(uses("asks_to_run("), asks("tab.rs: 1", "running.rs: 1"));
    assert_eq!(uses("ways.runs("), ["desktop/crates/kubernetes/src/running.rs: 1"]);
    // It reads a release's values, for a press.
    assert_eq!(uses("ways.renders("), ["desktop/crates/kubernetes/src/charting.rs: 1"]);
    assert_eq!(uses("Agreed(self)"), ["core/crates/kube/src/tab.rs: 1"]);
    assert_eq!(uses("Command { program,"), ["core/crates/kube/src/tab.rs: 1"]);
    // Made nowhere but there.
    assert_eq!(uses("Confirmed("), ["core/crates/kube/src/change.rs: 2"]);
}
