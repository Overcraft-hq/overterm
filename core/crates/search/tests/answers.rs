//! ⌘F and Go to File as Swift's `FuzzyMatch`, `CheckoutSearch`,
//! `GoToFileQuery`, `PaneTextSearch` and `SpotlightModel` answer them
//! (`Tests/Answers/search`).

use overterm_answers::{load, text, texts};
use overterm_search::checkout::{self, ContentMatch, GoToFileQuery, Options};
use overterm_search::fuzzy_score;
use overterm_search::panes::{self, PaneMatch, Source};
use overterm_search::spotlight::{self, Results, Row, Scope};
use serde_json::{Value, json};

const FILES: [&str; 10] = [
    "README.md",
    "Sources/App/main.swift",
    "Sources/App/MainView.swift",
    "Sources/Core/Ledger.swift",
    "Tests/LedgerTests.swift",
    "docs/rust.md",
    "Package.swift",
    "Sources/App/Résumé.swift",
    "scripts/build-ghostty.sh",
    "a/b/c/deep_main.swift",
];

fn files() -> Vec<String> {
    FILES.map(String::from).to_vec()
}

fn flag(input: &Value, field: &str) -> bool {
    input[field].as_bool().unwrap_or_else(|| panic!("{field}: {input}"))
}

fn count(input: &Value, field: &str) -> usize {
    usize::try_from(input[field].as_u64().unwrap_or_else(|| panic!("{field}: {input}")))
        .expect("a count")
}

#[test]
fn fuzzy_names_and_go_to_file() {
    load("search", "fuzzy")
        .check(|input| json!(fuzzy_score(text(input, "query"), text(input, "candidate"))));
    load("search", "ranked").check(|input| {
        let found = checkout::ranked(
            &files(),
            text(input, "query"),
            count(input, "limit"),
            &texts(input, "recent"),
        );
        json!({ "items": found.items, "cut": found.cut })
    });
    let typed = load("search", "go-to-file");
    typed.check(|input| {
        let query = GoToFileQuery::parse(input.as_str().expect("a query"));
        let recent = ["docs/rust.md".to_string(), "gone.txt".to_string()];
        json!({ "name": query.name, "line": query.line, "column": query.column, "rows": query.ranked(&files(), &recent, 4) })
    });
}

fn match_json(found: &ContentMatch) -> Value {
    json!([found.path, found.line, found.text])
}

#[test]
fn git_grep() {
    load("search", "grep-arguments").check(|input| {
        let options = Options {
            match_case: flag(input, "matchCase"),
            whole_word: flag(input, "wholeWord"),
            regex: flag(input, "regex"),
        };
        json!(checkout::grep_arguments(text(input, "query"), options, 3))
    });
    load("search", "regex-refusal")
        .check(|input| json!(checkout::regex_refusal(input.as_str().expect("stderr"))));
    let parsed = load("search", "parse-grep");
    parsed.check(|input| {
        json!(
            checkout::parse_grep(input.as_str().expect("output"))
                .iter()
                .map(match_json)
                .collect::<Vec<_>>()
        )
    });
    load("search", "parse-grep-crlf").check(|input| {
        json!(
            checkout::parse_grep(input.as_str().expect("output"))
                .iter()
                .map(match_json)
                .collect::<Vec<_>>()
        )
    });
    let matches: Vec<ContentMatch> = (0..12)
        .map(|at| ContentMatch {
            path: if at < 5 {
                "a".into()
            } else if at < 7 {
                "b".into()
            } else {
                format!("c{at}")
            },
            line: at,
            text: format!("t{at}"),
        })
        .collect();
    load("search", "collect").check(|input| {
        let found = checkout::collect(&matches, count(input, "perFile"), count(input, "limit"), flag(input, "stopped"));
        json!({ "lines": found.items.iter().map(|it| it.line).collect::<Vec<_>>(), "cut": found.cut })
    });
}

#[test]
fn panes_that_printed_it() {
    load("search", "pane-matches").check(|input| {
        let sources: Vec<Source> = input["sources"]
            .as_array()
            .expect("sources")
            .iter()
            .map(|it| Source {
                tab_id: "11111111-2222-3333-4444-555555555555".into(),
                pane_index: count(it, "pane"),
                tab_title: text(it, "title").into(),
                pane_count: count(it, "count"),
                text: text(it, "text").into(),
                hides_text: flag(it, "hides"),
            })
            .collect();
        json!(
            panes::matches(text(input, "query"), &sources)
                .iter()
                .map(|it| json!({ "pane": it.pane_index, "title": it.title(), "lines": it.lines, "context": it.context, "tab": it.tab_id }))
                .collect::<Vec<_>>()
        )
    });
    load("search", "context")
        .check(|input| json!(panes::context(text(input, "line"), text(input, "needle"))));
}

fn row_json(row: &Row) -> Value {
    match row {
        Row::Terminal { total } => json!({ "terminal": total }),
        Row::File(path) => json!({ "file": path }),
        Row::Content(found) => json!({ "content": match_json(found) }),
        Row::Note(found) => json!({ "note": match_json(found) }),
        Row::Pane(found) => json!({ "pane": found.title() }),
        Row::More { scope, count, cut } => {
            json!({ "more": scope.name(), "count": count, "cut": cut })
        }
        Row::Refine(scope) => json!({ "refine": scope.name() }),
    }
}

#[test]
fn rows_and_words() {
    load("search", "rows").check(|input| {
        let scope = Scope::from_name(text(input, "scope")).expect("a scope");
        let query = text(input, "query");
        let cut: Vec<Scope> =
            texts(input, "cut").iter().filter_map(|it| Scope::from_name(it)).collect();
        let full = flag(input, "full");
        let results = if full {
            Results {
                terminal_total: Some(4),
                names: (1..=7).map(|it| format!("file{it}.swift")).collect(),
                contents: (1..=3)
                    .map(|it| ContentMatch {
                        path: "a.swift".into(),
                        line: it,
                        text: format!("line {it}"),
                    })
                    .collect(),
                notes: (1..=2)
                    .map(|it| ContentMatch {
                        path: format!("Note {it}.md"),
                        line: 0,
                        text: format!("Note {it}"),
                    })
                    .collect(),
                panes: (0..6)
                    .map(|it| PaneMatch {
                        tab_id: "11111111-2222-3333-4444-555555555555".into(),
                        pane_index: it,
                        tab_title: "tab".into(),
                        pane_count: 6,
                        lines: 1,
                        context: None,
                    })
                    .collect(),
                cut: cut.clone(),
            }
        } else {
            Results { cut: cut.clone(), ..Results::default() }
        };
        let rows = spotlight::rows(scope, query, &results);
        let mut answer = serde_json::Map::new();
        answer.insert("rows".into(), json!(rows.iter().map(row_json).collect::<Vec<_>>()));
        answer.insert("ids".into(), json!(rows.iter().map(Row::id).collect::<Vec<_>>()));
        answer.insert(
            "targets".into(),
            json!(
                rows.iter()
                    .map(|it| it.file_target().map(|(path, line)| json!([path, line])))
                    .collect::<Vec<_>>()
            ),
        );
        for searching in [false, true] {
            for unavailable in [false, true] {
                let key = format!(
                    "status-{}{}",
                    if searching { "s" } else { "-" },
                    if unavailable { "u" } else { "-" }
                );
                let status = spotlight::status(
                    scope,
                    query,
                    &rows,
                    searching,
                    unavailable,
                    (!full).then_some("git failed"),
                    (!cut.is_empty()).then_some("Not a regular expression git can read"),
                    if full { 2 } else { 1 },
                );
                answer.insert(key, json!(status));
            }
        }
        Value::Object(answer)
    });
    load("search", "words").check(|_| {
        let titles = Scope::ALL.map(Scope::title);
        let counts = [
            spotlight::count_label(None, true),
            spotlight::count_label(Some(3), false),
            spotlight::count_label(Some(50), true),
        ];
        let not_downloaded = [0, 1, 7].map(spotlight::not_downloaded_line);
        let insertions = [
            spotlight::insertion("Sources/main.swift", None),
            spotlight::insertion("a b/c.swift", Some(12)),
            spotlight::insertion("it's.txt", Some(3)),
        ];
        json!({ "titles": titles, "counts": counts, "notDownloaded": not_downloaded, "insertions": insertions })
    });
    load("search", "needle")
        .check(|input| json!(spotlight::needle(input.as_str().expect("a selection"))));
}
