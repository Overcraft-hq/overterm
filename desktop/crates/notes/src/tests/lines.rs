use std::collections::HashSet;
use std::fs;

use jiff::civil::date;
use overterm_notes::index::{Index, Known, Update};
use overterm_notes::vault::Vault;

use crate::rows::{self, above, lines};
use crate::sides::{self, Asked, Side, SideLine};

fn vault(files: &[(&str, &str)]) -> (tempfile::TempDir, Vault, Index) {
    let folder = tempfile::tempdir().unwrap();
    for (path, text) in files {
        let place = folder.path().join(path);
        fs::create_dir_all(place.parent().unwrap()).unwrap();
        fs::write(place, text).unwrap();
    }
    let vault = Vault::new(folder.path());
    let mut index = Index::default();
    index.take(Update::all(&vault, &Known::default()));
    (folder, vault, index)
}

fn drawn(lines: &[rows::Line]) -> Vec<String> {
    let line = |it: &rows::Line| {
        let folder = it.folder.as_ref().map(|it| format!(" ({it})")).unwrap_or_default();
        format!("{}{}{folder}", "  ".repeat(it.depth), it.title)
    };
    lines.iter().map(line).collect()
}

#[test]
fn folders_come_first_and_only_open_ones_have_their_notes_under_them() {
    let (_folder, vault, _) = vault(&[
        ("Zebra.md", ""),
        ("note 10.md", ""),
        ("note 9.md", ""),
        ("Work/Plan.md", ""),
        ("Work/Old/Then.md", ""),
        (".obsidian/app.json", r#"{"userIgnoreFilters":["Hidden/"]}"#),
        ("Hidden/Secret.md", ""),
    ]);
    let tree = vault.tree().root;
    let open = |all: &[&str]| all.iter().map(|it| (*it).to_owned()).collect::<HashSet<_>>();
    let lines = |query: &str, all: &[&str]| drawn(&lines(&tree, query, &open(all), None));
    assert_eq!(lines("", &[]), ["Work", "note 9", "note 10", "Zebra"]);
    assert_eq!(lines("", &["Work"]), ["Work", "  Old", "  Plan", "note 9", "note 10", "Zebra"]);
    // Nothing that is found is in a closed folder.
    assert_eq!(lines(" THEN ", &[]), ["Work", "  Old", "    Then"]);
    assert_eq!(lines("nothing of the kind", &["Work"]), [""; 0]);
}

#[test]
fn a_tags_notes_stand_without_their_folders() {
    let (_folder, vault, index) =
        vault(&[("b.md", "#idea"), ("Work/a.md", "#idea/small"), ("c.md", "none")]);
    let tagged = index.tagged("idea").into_iter().map(ToOwned::to_owned).collect();
    let tree = vault.tree().root;
    let of = |query: &str| drawn(&lines(&tree, query, &HashSet::new(), Some(&tagged)));
    assert_eq!(of(""), ["a (Work)", "b ()"]);
    assert_eq!(of("B"), ["b ()"]);
}

#[test]
fn a_paths_folders() {
    assert_eq!(above("a/b/c.md").collect::<Vec<_>>(), ["a", "a/b"]);
    assert_eq!(above("c.md").count(), 0);
}

fn said(side: Side, index: &Index, asked: &Asked<'_>) -> Vec<String> {
    let lines = sides::lines(side, index, asked, date(2026, 3, 1));
    let words = lines.iter().map(|line| match line {
        SideLine::Subject(path) => format!("[{path}]"),
        SideLine::Title(words) => format!("{words}:"),
        SideLine::Says(words) => (*words).to_owned(),
        SideLine::From { title, says, line, .. } => format!("{title}:{line} {says}"),
        SideLine::To { title, .. } => format!("→ {title}"),
        SideLine::Unwritten(name) => format!("? {name}"),
        SideLine::Heading { text, depth, line } => format!("{depth} {text} {line}"),
        SideLine::Tag { tag, count, is_picked, .. } => format!("#{tag} {count} {is_picked}"),
        SideLine::Group { title, count, is_open, .. } => format!("{title} {count} {is_open}"),
        SideLine::Task(it) => {
            let late = if it.is_overdue { "!" } else { "" };
            format!("[{}] {}{late}", if it.is_done { "x" } else { " " }, it.text)
        }
        SideLine::More(words) => words.clone(),
    });
    words.collect()
}

#[test]
fn what_stands_beside_a_note() {
    let (_folder, _, index) = vault(&[
        (
            "Plan.md",
            "# Plan\n\n## First\n\nSee [[Idea]] and [[Nowhere]].\n\n- [ ] one 📅 2026-02-01\n- [x] two\n#work",
        ),
        ("Idea.md", "text\n[[Plan]] and again [[Plan]]\n- [ ] three"),
    ]);
    let asked = Asked { subject: Some("Plan.md"), is_in_front: true, ..Asked::default() };
    let of = |side, asked: &Asked<'_>| said(side, &index, asked);
    assert_eq!(
        of(Side::Links, &asked),
        ["Linked from:", "Idea:1 [[Plan]] and again [[Plan]]", "Links to:", "→ Idea", "? Nowhere"]
    );
    assert_eq!(of(Side::Outline, &asked), ["0 Plan 0", "1 First 2"]);
    assert_eq!(of(Side::Tasks, &asked), ["[ ] one!", "[x] two"]);
    let picked = Asked { tag: Some("Work"), ..asked.clone() };
    assert_eq!(of(Side::Tags, &picked), ["#work 1 true"]);

    // The last note, while something else is in front; one that is gone is none.
    let last = Asked { is_in_front: false, ..asked.clone() };
    assert_eq!(of(Side::Outline, &last)[0], "[Plan.md]");
    let gone = Asked { subject: Some("Gone.md"), ..last };
    assert_eq!(of(Side::Links, &gone), ["Open a note to see what links to it"]);

    let vaults = Asked { is_vaults: true, query: "three", ..asked.clone() };
    assert_eq!(of(Side::Tasks, &vaults), ["Idea 1 true", "[ ] three"]);
    let folded = HashSet::from(["Idea.md".to_owned()]);
    let vaults = Asked { folded: Some(&folded), ..vaults };
    assert_eq!(of(Side::Tasks, &vaults), ["Idea 1 false"]);
    let none = Asked { query: "nothing", ..vaults };
    assert_eq!(of(Side::Tasks, &none), ["No open tasks match"]);
}
