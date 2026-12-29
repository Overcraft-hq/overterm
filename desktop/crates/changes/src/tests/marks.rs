//! The files' marks: Swift's answers, and what is ignored.

use std::path::Path;

use overterm_answers::load;
use overterm_git::status::{ChangedFile, Kind};
use serde_json::{Map, Value as Json, json};

use crate::marks::{FileMark, TreeMarks};
use crate::read::split_ignored;

fn kind(name: &str) -> Kind {
    match name {
        "modified" => Kind::Modified,
        "added" => Kind::Added,
        "deleted" => Kind::Deleted,
        "renamed" => Kind::Renamed,
        "untracked" => Kind::Untracked,
        "conflicted" => Kind::Conflicted,
        "typeChanged" => Kind::TypeChanged,
        other => panic!("no kind {other}"),
    }
}

fn named(marks: &std::collections::BTreeMap<String, FileMark>) -> Json {
    Json::Object(
        marks.iter().map(|(path, mark)| (path.clone(), json!(mark.name()))).collect::<Map<_, _>>(),
    )
}

#[test]
fn as_swift_marks_them() {
    load("git", "tree-marks").check(|input| {
        let changed: Vec<ChangedFile> = input["changed"]
            .as_array()
            .expect("pairs")
            .iter()
            .map(|pair| ChangedFile {
                path: pair[0].as_str().expect("a path").to_owned(),
                original: None,
                kind: kind(pair[1].as_str().expect("a kind")),
                staged: false,
                unstaged: true,
                added: None,
                removed: None,
                unmerged: None,
            })
            .collect();
        let marks = TreeMarks::of(&changed);
        json!({"files": named(&marks.files), "folders": named(&marks.folders)})
    });
}

#[test]
fn what_is_ignored_is_faint_and_said() {
    let said = "!! target/\0 M src/a.rs\0R  new.rs\0!! old.rs\0?? notes\0!! .env\0";
    let (rest, ignored) = split_ignored(said);
    assert_eq!(ignored, ["target/", ".env"]);
    // A rename's source is its own, never an ignored file.
    assert_eq!(rest, " M src/a.rs\0R  new.rs\0!! old.rs\0?? notes\0");
    let changed = overterm_git::status::porcelain(&rest);
    let marks = TreeMarks::of(&changed).marks(Path::new("/w/shop"), &ignored);
    let target = &marks[Path::new("/w/shop/target")];
    assert!(target.is_faint && target.color.is_none() && target.says == "ignored");
    assert_eq!(marks[Path::new("/w/shop/src")].says, "has changes");
    assert_eq!(marks[Path::new("/w/shop/src/a.rs")].says, "modified");
    assert_eq!(marks[Path::new("/w/shop/notes")].says, "untracked");
}
