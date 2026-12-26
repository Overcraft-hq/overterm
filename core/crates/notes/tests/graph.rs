//! The vault as a picture, and what typing in a note offers.

use jiff::ZonedDateTime;
use overterm_notes::completion::{Candidate, Completion, Wanted};
use overterm_notes::graph::{Graph, Shown};
use overterm_notes::index::Index;
use overterm_notes::obsidian::Settings;
use overterm_notes::parser;
use overterm_notes::vault::Facts;
use overterm_text::{Cancel, Rope};

fn index(notes: &[(&str, &str)]) -> Index {
    let mut index = Index::default();
    for (path, text) in notes {
        index.set(path, text, Facts::default());
    }
    index
}

fn five() -> Index {
    index(&[
        ("A.md", "[[B]] [[C]]"),
        ("B.md", "[[A]] [[D]]"),
        ("C.md", ""),
        ("D.md", "[[Missing]] [[missing]] ![[no.png]] [[D]] [[#x]]"),
        ("Lonely.md", ""),
    ])
}

fn paths(graph: &Graph) -> Vec<&str> {
    graph.nodes.iter().map(|node| &*node.path).collect()
}

fn at(graph: &Graph, path: &str) -> usize {
    graph.nodes.iter().position(|node| node.path == path).unwrap()
}

// The graph

#[test]
fn the_whole_vault_with_the_unlinked_or_without() {
    let index = five();
    let graph = Graph::new(&index, &Shown::default());
    assert_eq!(paths(&graph), ["A.md", "B.md", "C.md", "D.md", "Lonely.md"]);
    // Once, though both link the other.
    assert_eq!(graph.edges, [(0, 1), (0, 2), (1, 3)]);
    let links: Vec<usize> = graph.nodes.iter().map(|node| node.links).collect();
    assert_eq!(links, [2, 2, 1, 1, 0]);
    let linked = Graph::new(&index, &Shown { unlinked: false, ..Shown::default() });
    assert_eq!(paths(&linked), ["A.md", "B.md", "C.md", "D.md"]);
}

#[test]
fn around_a_note_as_far_as_asked() {
    let index = five();
    let around = |path, links| {
        let shown = Shown { around: Some((path, links)), ..Shown::default() };
        Graph::new(&index, &shown).nodes.into_iter().map(|node| node.path).collect::<Vec<_>>()
    };
    assert_eq!(around("C.md", 1), ["A.md", "C.md"]);
    assert_eq!(around("C.md", 2), ["A.md", "B.md", "C.md"]);
    assert_eq!(around("C.md", usize::MAX), ["A.md", "B.md", "C.md", "D.md"]);
    assert_eq!(around("Lonely.md", 1), ["Lonely.md"]);
}

#[test]
fn linked_notes_stand_closer_than_the_unlinked() {
    let index = five();
    let lay_out = || {
        let mut graph = Graph::new(&index, &Shown::default());
        assert!(graph.lay_out(&Cancel::default()));
        graph
    };
    let graph = lay_out();
    let distance = |one, other| {
        let (one, other) = (&graph.nodes[at(&graph, one)], &graph.nodes[at(&graph, other)]);
        (one.x - other.x).hypot(one.y - other.y)
    };
    assert!(distance("A.md", "B.md") < distance("C.md", "Lonely.md"));
    assert!(graph.nodes.iter().all(|node| node.x.is_finite() && node.y.is_finite()));
    assert_eq!(graph, lay_out());

    let mut one = Graph::new(&index, &Shown { around: Some(("C.md", 1)), ..Shown::default() });
    let cancelled = Cancel::default();
    cancelled.cancel();
    assert!(!one.lay_out(&cancelled));
    one.nodes.truncate(1);
    one.edges.clear();
    assert!(one.lay_out(&Cancel::default()));
    assert_eq!((one.nodes[0].x, one.nodes[0].y), (0.0, 0.0));
    assert!(Graph::default().lay_out(&Cancel::default()));
}

#[test]
fn what_is_not_written_yet_joins_when_asked() {
    let index = five();
    assert!(Graph::new(&index, &Shown::default()).nodes.iter().all(|node| node.is_written));
    let graph = Graph::new(&index, &Shown { unwritten: true, ..Shown::default() });
    let missing = at(&graph, "Missing");
    // Two spellings of one note.
    assert!(!paths(&graph).contains(&"missing"));
    assert_eq!(graph.nodes[missing].spoken(), "Missing, not written yet, 1 link");
    assert!(graph.edges.contains(&(at(&graph, "D.md"), missing)));
    let shown = Shown { unwritten: true, unlinked: false, around: None };
    let linked = Graph::new(&index, &shown);
    assert_eq!(paths(&linked), ["A.md", "B.md", "C.md", "D.md", "Missing", "no.png"]);
}

#[test]
fn nodes_are_found_and_the_folders_named() {
    let index = index(&[
        ("Work/Plan.md", "[[Planning]] [[Replan]]"),
        ("Work/Planning.md", ""),
        ("Home/Replan.md", ""),
        ("Top.md", ""),
    ]);
    let graph = Graph::new(&index, &Shown::default());
    let names =
        |found: Vec<usize>| found.into_iter().map(|at| graph.nodes[at].name()).collect::<Vec<_>>();
    for query in ["plan", " PLÁN "] {
        assert_eq!(names(graph.find(query)), ["Plan", "Planning", "Replan"], "{query}");
    }
    assert_eq!(names(graph.find("  ")), [""; 0]);
    assert_eq!((graph.folders(7), graph.folders(1)), (vec!["Work", "Home"], vec!["Work"]));
    let (plan, top) = (at(&graph, "Work/Plan.md"), at(&graph, "Top.md"));
    assert_eq!(graph.nodes[plan].spoken(), "Plan, in Work, 2 links");
    assert_eq!(graph.nodes[top].spoken(), "Top, 0 links");

    assert_eq!(graph.reading_order(Some("Top.md"), &[], 2), [top, plan]);
    let replan = at(&graph, "Home/Replan.md");
    assert_eq!(graph.reading_order(None, &graph.find("replan"), 9)[0], replan);
    assert_eq!(graph.reading_order(None, &[], 9).len(), 4);
    let middle = graph.middle(&[plan, top]).unwrap();
    assert_eq!(middle.0, (graph.nodes[plan].x + graph.nodes[top].x) / 2.0);
    assert_eq!((graph.middle(&[]), graph.middle(&[99])), (None, None));
}

// Completion

/// `|` is the caret; the answer is what is wanted, what was typed, and what
/// would be replaced.
fn asked(text: &str) -> Option<(Wanted, String, String)> {
    let at = text.find('|').unwrap();
    let text = text.replacen('|', "", 1);
    let found = Completion::at(&Rope::from_str(&text), at)?;
    Some((found.wanted, found.typed, text[found.range].to_owned()))
}

#[test]
fn what_is_wanted_is_read_from_the_line() {
    let heading = |of: &str| Wanted::Heading { of: of.to_owned() };
    for (text, wanted, typed, replaced) in [
        ("See [[Pla|", Wanted::Link, "Pla", "Pla"),
        ("See [[|", Wanted::Link, "", ""),
        ("See [[Pla|]] there", Wanted::Link, "Pla", "Pla]]"),
        ("[[a]] [[ş|]", Wanted::Link, "ş", "ş"),
        ("[[My Note#Go|", heading("My Note"), "Go", "Go"),
        ("[[My Note#Goals#Ri|]]", heading("My Note"), "Ri", "Ri]]"),
        ("[[#|", heading(""), "", ""),
        ("text #pro|", Wanted::Tag, "pro", "pro"),
        ("(#pro/ş|", Wanted::Tag, "pro/ş", "pro/ş"),
        ("text #|", Wanted::Tag, "", ""),
        ("#a|", Wanted::Tag, "a", "a"),
        ("one\n/tab|", Wanted::Command, "tab", "/tab"),
        ("  /|", Wanted::Command, "", "/"),
        ("```\na\n```\n#x|", Wanted::Tag, "x", "x"),
        ("---\nsta|", Wanted::Property, "sta", "sta"),
        ("---\r\na: b\r\nsta|\r\n---\r\n", Wanted::Property, "sta", "sta"),
        ("---\ntags: [work, pro|", Wanted::Tag, "pro", "pro"),
        ("---\ntags: wo|", Wanted::Tag, "wo", "wo"),
        ("---\nTags: [#wo|]", Wanted::Tag, "wo", "wo"),
        ("---\ntags:\n  - work\n  - pro|\n---\n", Wanted::Tag, "pro", "pro"),
        ("---\ntags:\n- |", Wanted::Tag, "", ""),
        ("---\nup: \"[[Pla|", Wanted::Link, "Pla", "Pla"),
    ] {
        let expected = (wanted, typed.to_owned(), replaced.to_owned());
        assert_eq!(asked(text), Some(expected), "{text:?}");
    }
    for text in [
        "[[Done]] and more|",
        "#|",
        "# Heading|",
        "a#b|",
        "a /tab|",
        "/usr/bin|",
        "|",
        "sta|",
        "```bash\n#x|",
        "```bash\n/tab|",
        "```\n[[ -f a|",
        "---\n|",
        "---\nstatus: draft #com|",
        "---\n/pa|",
        "---\naliases:\n  - pro|",
        "---\ntags: [a] b|",
        "-|--\na: b\n---",
        "---\na: [b, c|",
        "---\na: b\n---|",
        "---\na: b\n---\nsta|",
    ] {
        assert_eq!(asked(text), None, "{text:?}");
    }
    // `|` in the link itself.
    assert_eq!(Completion::at(&Rope::from_str("[[Note|ali"), 10), None);
}

#[test]
fn candidates_come_from_the_vault() {
    let mut index = index(&[
        ("Projects/Plan.md", "# Goals\n## Risks: C# | F#\n#work #work/overterm"),
        ("Home/Plan.md", "---\nstatus: draft\ntags: [work]\n---\n# Here"),
        ("Ideas.md", "---\nstatus: done\nstarted: 2026-01-01\n---\n"),
    ]);
    index.set_file("img/plan.png", Facts::default());
    let now: ZonedDateTime = "2026-03-07T09:05:01+00:00[UTC]".parse().unwrap();
    let offered = |text: &str, source: &str| -> Vec<Candidate> {
        let found = Completion::at(&Rope::from_str(text), text.len()).unwrap();
        found.candidates(&index, source, &Settings::default(), &now)
    };
    let texts = |text: &str, source: &str| -> Vec<String> {
        offered(text, source).into_iter().map(|it| it.text).collect()
    };
    let here = "Ideas.md";
    assert_eq!(texts("[[plan", here), ["Home/Plan]]", "Projects/Plan]]", "plan.png]]"]);
    assert_eq!(texts("[[", here).len(), 3);
    assert_eq!(texts("[[Projects/Plan#ri", here), ["Risks C F]]"]);
    assert_eq!(texts("[[#", "Home/Plan.md"), ["Here]]"]);
    assert_eq!(texts("[[Nobody#", here), [""; 0]);
    // The heading that is offered is the one the link finds.
    let note = parser::parse("# Goals\n## Risks: C# | F#\n## Risks\n");
    assert_eq!((note.line_of("Risks C F"), note.line_of("risks")), (Some(1), Some(2)));
    assert_eq!((note.line_of("Risk"), note.line_of("###"), note.line_of("!")), (None, None, None));

    assert_eq!(texts("#wo", here), ["work", "work/overterm"]);
    assert_eq!(offered("#wo", here)[0].detail, "2");
    assert_eq!(texts("---\ntags: [wo", here), ["work", "work/overterm"]);
    assert_eq!(texts("---\nsta", here), ["status: ", "started: "]);
    let table = &offered("/tab", here)[0];
    assert_eq!((&*table.label, table.caret), ("Table", 2));
}
