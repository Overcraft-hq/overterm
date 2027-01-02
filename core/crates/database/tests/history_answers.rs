//! A connection's history against what Swift answered (`Tests/Answers/database`,
//! `DatabaseHistoryAnswerTests`): each connection's newest kept, and the
//! search over it.

use overterm_answers::load;
use overterm_database::history::{self, HistoryItem, PER_CONNECTION, Who, words};
use serde_json::{Value as Json, json};

const SHOP: &str = "6E1C2D0A-0000-4000-8000-000000000001";
const CACHE: &str = "6E1C2D0A-0000-4000-8000-000000000002";

fn item(connection: &str, sql: &str, error: Option<&str>, agent: Option<&str>) -> HistoryItem {
    HistoryItem {
        id: "6E1C2D0A-0000-4000-8000-0000000000AA".into(),
        connection: connection.into(),
        sql: sql.into(),
        date: 0.0,
        rows: None,
        error: error.map(str::to_owned),
        agent: agent.map(str::to_owned),
        refused: None,
    }
}

fn with(mut item: HistoryItem, rows: Option<i64>, refused: bool) -> HistoryItem {
    item.rows = rows;
    item.refused = refused.then_some(true);
    item
}

fn items() -> Vec<HistoryItem> {
    vec![
        with(item(SHOP, "SELECT * FROM Orders WHERE id = 1", None, None), Some(1), false),
        item(SHOP, "DELETE FROM orders", Some("permission denied for table orders"), None),
        with(item(CACHE, "GET session:1", None, None), Some(1), false),
        with(
            item(SHOP, "UPDATE users SET name = 'Çağla'", None, Some("Claude Code in “shop”")),
            Some(3),
            false,
        ),
        with(item(SHOP, "DROP TABLE users", None, Some("Codex in “api”")), None, true),
        with(item(SHOP, "select count(*) from ÜRÜNLER", None, None), Some(1), false),
    ]
}

#[test]
fn matching() {
    let items = items();
    load("database", "history-matching").check(|input| {
        let connection = if input["connection"] == "shop" { SHOP } else { CACHE };
        let who =
            Who::ALL.into_iter().find(|it| it.title() == input["who"].as_str().unwrap()).unwrap();
        let found = history::matching(&items, connection, input["search"].as_str().unwrap(), who);
        Json::from(found.iter().map(|it| it.sql.clone()).collect::<Vec<_>>())
    });
}

#[test]
fn capped() {
    load("database", "history-capped").check(|input| {
        let shop = input["shop"].as_u64().unwrap() as usize;
        let cache = input["cache"].as_u64().unwrap() as usize;
        let mut items = Vec::new();
        for at in 0..shop.max(cache) {
            if at < shop {
                items.push(item(SHOP, &format!("shop {at}"), None, None));
            }
            if at < cache {
                items.push(item(CACHE, &format!("cache {at}"), None, None));
            }
        }
        let kept = history::capped(items);
        let last = |connection: &str| {
            kept.iter().rev().find(|it| it.connection == connection).map_or("", |it| &it.sql)
        };
        assert!(kept.iter().filter(|it| it.connection == SHOP).count() <= PER_CONNECTION);
        json!({"count": kept.len(), "lastShop": last(SHOP), "lastCache": last(CACHE)})
    });
}

#[test]
fn the_words() {
    let items = items();
    let lines = [
        item(SHOP, "x", Some("line one\nline two"), None),
        with(item(SHOP, "x", None, None), Some(0), false),
        with(item(SHOP, "x", None, Some("Codex")), None, true),
        with(item(SHOP, "x", Some("not allowed\nhere"), Some("Codex")), None, true),
    ];
    let agents: Vec<&HistoryItem> = items.iter().filter(|it| it.agent.is_some()).collect();
    load("database", "history-words").check(|input| {
        let now = 100_000.0;
        if let Some(seconds) = input.get("when") {
            return words::when(now - seconds.as_f64().unwrap(), now).into();
        }
        if let Some(count) = input.get("count") {
            return words::count(count.as_u64().unwrap() as usize).into();
        }
        if let Some(at) = input.get("item") {
            let item = &items[at.as_u64().unwrap() as usize];
            return json!({"outcome": words::outcome(item), "who": words::who(item)});
        }
        if let Some(at) = input.get("line") {
            return words::outcome(&lines[at.as_u64().unwrap() as usize]).into();
        }
        let list: &[&HistoryItem] = match input["agents"].as_str().unwrap() {
            "none" => &[],
            "both" => &agents,
            _ => &agents[..1],
        };
        words::agent_summary(list.iter().copied()).map_or(Json::Null, Json::from)
    });
}
