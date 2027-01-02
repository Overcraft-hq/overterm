//! `overterm_settings::search` against what Swift's `SettingsSearchIndex`
//! answered (`Tests/Answers/settings/search.jsonl`, `SettingsSearchAnswerTests`):
//! every setting, every command, the mouse's gestures, and the two pages'
//! keys the Swift test gives.

use overterm_answers::text;
use overterm_settings::search::{KeyGroup, PageKeys, SearchIndex, Shortcut};
use serde_json::{Map, Value, json};

fn group(title: &str, rows: &[(&str, &str)]) -> KeyGroup {
    KeyGroup {
        title: title.into(),
        rows: rows.iter().map(|(key, title)| Shortcut::new(title, key)).collect(),
    }
}

fn pages() -> Vec<PageKeys> {
    vec![
        PageKeys {
            page: "Docker".into(),
            groups: vec![
                group("Keys in the list", &[("↩", "Open the detail"), ("x", "Stop")]),
                group("Anywhere in the window", &[("⌘F", "Filter the list")]),
            ],
        },
        PageKeys {
            page: "Kubernetes".into(),
            groups: vec![group("Logs", &[("f", "Follow"), ("no key", "Wrap lines")])],
        },
    ]
}

#[test]
fn what_the_search_shows() {
    let index = SearchIndex::standard(pages());
    overterm_answers::load("settings", "search").check(|input| {
        let results = index.results(text(input, "query"));
        let mut rows = Map::new();
        let mut groups = Map::new();
        let mut counts = Map::new();
        for section in &results.section_results {
            let id = section.section.id().to_string();
            if !section.rows.is_empty() {
                rows.insert(id.clone(), json!(section.rows.iter().map(|it| it.key).collect::<Vec<_>>()));
            }
            if !section.groups.is_empty() {
                let shown: Vec<Value> =
                    section.groups.iter().map(|it| json!([it.title, it.specs.len()])).collect();
                groups.insert(id.clone(), json!(shown));
            }
            if section.count > 0 {
                counts.insert(id, json!(section.count));
            }
        }
        json!({
            "query": results.query,
            "searching": results.searching(),
            "sections": results.sections().iter().map(|it| it.id()).collect::<Vec<_>>(),
            "rows": rows,
            "groups": groups,
            "counts": counts,
            "about-page-only": results.about_page_only,
            "commands": results.commands.iter().map(|it| it.id).collect::<Vec<_>>(),
            "command-groups": results.command_groups.iter()
                .map(|it| json!([it.title, it.commands.iter().map(|it| it.id).collect::<Vec<_>>()]))
                .collect::<Vec<_>>(),
            "mouse": results.mouse.iter().map(|it| it.title.as_str()).collect::<Vec<_>>(),
            "page-keys": results.page_keys.iter()
                .map(|it| json!([it.heading, it.rows.iter().map(|row| json!([row.keys, row.title])).collect::<Vec<_>>()]))
                .collect::<Vec<_>>(),
        })
    });
}
