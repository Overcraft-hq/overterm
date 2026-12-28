//! ⌘K against what Swift answered (`Tests/Answers/palette`,
//! `PaletteAnswerTests`).

use overterm_answers::text;
use overterm_palette::history::{self, HistoryEntry, HistoryFilter};
use overterm_palette::rank::{self, Group, Ranked};
use overterm_palette::{rows, words};
use overterm_settings::keybindings::{COMMANDS, KeyFile, Keybindings};
use overterm_settings::store::{Files, Store};
use overterm_settings::value::Value;
use serde_json::{Map, Value as Json, json};

fn optional(input: &Json, field: &str) -> Option<String> {
    input[field].as_str().map(str::to_owned)
}

#[test]
fn what_a_row_says() {
    overterm_answers::load("palette", "normalized")
        .check(|input| json!(words::normalized(input.as_str().expect("a title"))));
    overterm_answers::load("palette", "stripping-key")
        .check(|input| json!(words::stripping_key(input.as_str().expect("a subtitle"))));
    overterm_answers::load("palette", "subtitle").check(|input| {
        json!(words::subtitle(
            optional(input, "subtitle").as_deref(),
            optional(input, "key").as_deref()
        ))
    });
    let values: Vec<(&str, Option<Value>)> = vec![
        ("on", Some(Value::Bool(true))),
        ("off", Some(Value::Bool(false))),
        ("int", Some(Value::Int(14))),
        ("negative", Some(Value::Int(-3))),
        ("double", Some(Value::Double(1.5))),
        ("whole double", Some(Value::Double(12.0))),
        ("empty string", Some(Value::String(String::new()))),
        ("string", Some(Value::String("Dracula".into()))),
        ("long string", Some(Value::String("abcdefghij".repeat(5)))),
        ("forty", Some(Value::String("x".repeat(40)))),
        ("empty list", Some(Value::List(vec![]))),
        ("list", Some(Value::List(vec!["a".into(), "b".into()]))),
        ("long list", Some(Value::List(["a", "b", "c", "d", "e"].map(String::from).to_vec()))),
        (
            "entries",
            Some(Value::Entries(
                [("prod".into(), [("class".into(), Value::String("production".into()))].into())]
                    .into(),
            )),
        ),
        (
            "two entries",
            Some(Value::Entries([("a".into(), [].into()), ("b".into(), [].into())].into())),
        ),
        (
            "records",
            Some(Value::Records(vec![
                [("title".into(), "x".into())].into(),
                [("title".into(), "y".into())].into(),
            ])),
        ),
        ("none", None),
    ];
    overterm_answers::load("palette", "describe").check(|input| {
        let name = input.as_str().expect("a name");
        let value = &values.iter().find(|it| it.0 == name).expect("a value").1;
        json!(words::describe(value.as_ref()))
    });
}

struct Text(Option<String>);

impl KeyFile for Text {
    fn read(&self) -> Option<String> {
        self.0.clone()
    }

    fn write(&mut self, _: &str) -> bool {
        false
    }
}

#[test]
fn a_commands_row_says_its_key_as_bound_now() {
    overterm_answers::load("palette", "command-keys").check(|input| {
        let keys = Keybindings::load(Text(optional(input, "text")), |_| None);
        let shown: Map<String, Json> =
            COMMANDS.iter().map(|it| (it.id.to_owned(), json!(rows::key_of(&keys, it)))).collect();
        Json::Object(shown)
    });
}

struct Row {
    id: String,
    group: Group,
    title: String,
    subtitle: Option<String>,
    keywords: Option<String>,
}

impl Ranked for Row {
    fn group(&self) -> Group {
        self.group
    }
    fn title(&self) -> &str {
        &self.title
    }
    fn subtitle(&self) -> Option<&str> {
        self.subtitle.as_deref()
    }
    fn keywords(&self) -> Option<&str> {
        self.keywords.as_deref()
    }
}

fn group(title: &str) -> Group {
    Group::ALL.into_iter().find(|it| it.title() == title).expect("a group")
}

#[test]
fn rows_are_ranked() {
    let given = overterm_answers::load("palette", "rows");
    let rows: Vec<Row> = given.cases()[0]
        .answer
        .as_array()
        .expect("rows")
        .iter()
        .map(|row| Row {
            id: text(row, "id").to_owned(),
            group: group(text(row, "group")),
            title: text(row, "title").to_owned(),
            subtitle: optional(row, "subtitle"),
            keywords: optional(row, "keywords"),
        })
        .collect();
    overterm_answers::load("palette", "rank").check(|input| {
        let scope = input["scope"].as_str().map(group);
        let query = text(input, "query");
        let ids: Vec<&str> =
            rank::rank(&rows, query, scope).into_iter().map(|it| rows[it].id.as_str()).collect();
        let mut counts = vec![json!([null, rank::count(&rows, query, None)])];
        counts
            .extend(Group::ALL.map(|it| json!([it.title(), rank::count(&rows, query, Some(it))])));
        json!({"ids": ids, "counts": counts})
    });
}

const NOW: f64 = 1_800_000_000.0;

fn entries() -> Vec<HistoryEntry> {
    let given = overterm_answers::load("palette", "history-entries");
    given.cases()[0]
        .answer
        .as_array()
        .expect("entries")
        .iter()
        .map(|it| HistoryEntry {
            command: text(it, "command").to_owned(),
            folder: optional(it, "folder"),
            exit: it["exit"].as_i64(),
            seconds: it["seconds"].as_f64(),
            last_run: NOW - it["hoursAgo"].as_f64().expect("hours") * 3600.0,
            runs: it["runs"].as_i64().expect("runs"),
        })
        .collect()
}

fn listed(found: &[HistoryEntry]) -> Json {
    json!(found.iter().map(|it| json!([it.command, it.folder])).collect::<Vec<_>>())
}

#[test]
fn history_is_ranked_and_browsed() {
    let entries = entries();
    overterm_answers::load("palette", "history-rank").check(|input| {
        let limit = input["limit"].as_u64().expect("a limit") as usize;
        let folder = optional(input, "folder");
        listed(&history::rank(&entries, text(input, "query"), folder.as_deref(), NOW, limit))
    });
    overterm_answers::load("palette", "history-browse").check(|input| {
        let flag = |field: &str| input[field].as_bool().expect("a flag");
        let filter = HistoryFilter {
            text: text(input, "text").to_owned(),
            failed_only: flag("failedOnly"),
            this_checkout: flag("thisCheckout"),
        };
        listed(&history::browse(&entries, &filter, optional(input, "checkout").as_deref()))
    });
    overterm_answers::load("palette", "history-words").check(|input| {
        let entry = &entries[input.as_u64().expect("an index") as usize];
        json!({
            "outcome": entry.outcome(),
            "duration": entry.duration(),
            "failed": entry.failed(),
            "ago": entry.ago(NOW),
        })
    });
    overterm_answers::load("palette", "is-inside").check(|input| {
        json!(history::is_inside(optional(input, "folder").as_deref(), text(input, "checkout")))
    });
    overterm_answers::load("palette", "unextended")
        .check(|input| json!(history::unextended(input.as_str().expect("a line"))));
    overterm_answers::load("palette", "carries-secret")
        .check(|input| json!(history::carries_secret(input.as_str().expect("a command"))));
    overterm_answers::load("palette", "shell-history").check(|input| {
        let limit = input["limit"].as_u64().expect("a limit") as usize;
        let read = history::from_shell_history(text(input, "text"), NOW, limit);
        json!(read.iter().map(|it| it.command.as_str()).collect::<Vec<_>>())
    });
}

struct Empty;

impl Files for Empty {
    fn settings(&self) -> Option<String> {
        None
    }
    fn write_settings(&mut self, _: &str) -> bool {
        false
    }
    fn confirmed(&self) -> Option<String> {
        None
    }
    fn write_confirmed(&mut self, _: &str) {}
}

#[test]
fn every_setting_is_a_row() {
    let store = Store::launch(Empty);
    let values = |key: &str| store.value(key);
    let made = rows::setting_rows(&values);
    overterm_answers::load("palette", "setting-rows").check(|input| {
        let key = input.as_str().expect("a key");
        let row = made.iter().find(|it| it.key == key).expect("a row");
        let spec = overterm_settings::schema::spec(key).expect("a setting");
        json!({
            "id": row.id,
            "title": row.title,
            "subtitle": row.subtitle,
            "keywords": row.keywords,
            "guarded": rows::is_guarded(spec),
            "verb": row.verb,
            "alternate": row.alternate,
        })
    });
}
