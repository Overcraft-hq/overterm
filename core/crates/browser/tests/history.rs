//! History and downloads, against what Swift answered (`Tests/Answers/browser`,
//! `BrowserHistoryAnswerTests`).

use std::path::Path;

use overterm_answers::load;
use overterm_browser::downloads;
use overterm_browser::history::{self, Entry};
use overterm_browser::url::Url;
use serde_json::{Value, json};

const NOW: f64 = 1_800_000_000.0;

fn entry(id: i64, url: &str, title: &str, visits: i64, age: f64, frecency: f64) -> Entry {
    Entry {
        id,
        profile: history::DEFAULT_PROFILE.into(),
        url: url.into(),
        title: title.into(),
        visit_count: visits,
        typed_count: 0,
        last_visit: NOW - age,
        frecency,
    }
}

fn entries() -> Vec<Entry> {
    let day = 86_400.0;
    vec![
        entry(1, "https://github.com/overcraft/overterm", "Overterm on GitHub", 9, 3600.0, 900.0),
        entry(
            2,
            "https://www.google.com/search?q=rust",
            "rust - Google Search",
            2,
            day * 20.0,
            200.0,
        ),
        entry(3, "http://localhost:5173/", "Vite App", 30, 60.0, 3000.0),
        entry(4, "https://docs.rs/gpui/latest/gpui/", "gpui - Rust", 4, day * 100.0, 5000.0),
        entry(5, "https://github.com/zed-industries/zed", "Zed", 1, day * 2.0, 100.0),
        entry(6, "https://Ünicode.example/çay", "Çay Saati", 1, 0.0, 50.0),
    ]
}

/// A number as Swift's JSON writes it: a whole one without its point.
fn number(it: f64) -> Value {
    if it.fract() == 0.0 && it.abs() < 1e15 { json!(it as i64) } else { json!(it) }
}

fn ids(found: &[Entry]) -> Value {
    json!(found.iter().map(|it| it.id).collect::<Vec<_>>())
}

#[test]
fn records() {
    load("browser", "history-records").check(|input| {
        let url = Url::parse(input["url"].as_str().unwrap());
        let flag = |key: &str| input[key].as_bool().unwrap();
        json!({
            "records": history::records(url.as_ref(), flag("private"), flag("agent"), flag("enabled")),
            "visitable": history::visitable(url.as_ref()),
        })
    });
}

#[test]
fn frecency() {
    load("browser", "history-frecency").check(|input| {
        let visits: Vec<f64> = input["ages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|it| NOW - it.as_f64().unwrap() * 86_400.0)
            .collect();
        let count = input["count"].as_i64().unwrap();
        number(history::frecency(&visits, count, input["typed"].as_i64().unwrap(), NOW))
    });
}

#[test]
fn matches() {
    let all = entries();
    load("browser", "history-matches").check(|input| {
        let text = input.as_str().unwrap();
        let words = history::words(text);
        let matching: Vec<Entry> =
            all.iter().filter(|it| history::matches(it, &words)).cloned().collect();
        json!({
            "words": words,
            "fts": history::fts_query(&words),
            "matches": ids(&matching),
            "ranked": ids(&history::ranked(&all, text, NOW, 3)),
        })
    });
}

#[test]
fn ranks() {
    let all = entries();
    load("browser", "history-rank").check(|input| {
        let entry = all.iter().find(|it| Some(it.id) == input.as_i64()).unwrap();
        number(history::rank(entry, NOW))
    });
}

#[test]
fn inline_completion() {
    let mut ranked = entries();
    ranked.sort_by(|a, b| history::rank(b, NOW).total_cmp(&history::rank(a, NOW)));
    load("browser", "history-inline")
        .check(|input| json!(history::inline_completion(input.as_str().unwrap(), &ranked)));
}

#[test]
fn bare() {
    load("browser", "history-bare").check(|input| json!(history::bare(input.as_str().unwrap())));
}

#[test]
fn download_names() {
    load("browser", "download-name").check(|input| {
        let url = input["url"].as_str().and_then(Url::parse);
        json!(downloads::safe_name(input["suggested"].as_str().unwrap(), url.as_ref()))
    });
}

#[test]
fn download_places() {
    load("browser", "download-unique").check(|input| {
        let there: Vec<&str> =
            input["there"].as_array().unwrap().iter().map(|it| it.as_str().unwrap()).collect();
        let exists =
            |path: &Path| there.iter().any(|it| path.file_name().is_some_and(|name| name == *it));
        let place =
            downloads::unique(input["name"].as_str().unwrap(), Path::new("/downloads"), exists);
        json!(place.file_name().unwrap().to_string_lossy())
    });
}

#[test]
fn download_attachments() {
    load("browser", "download-attachment").check(|input| {
        let headers = input.as_object().unwrap();
        json!(downloads::is_attachment(
            headers.iter().map(|(key, value)| (key.as_str(), value.as_str().unwrap()))
        ))
    });
}
