//! The row of chrome, and how an address is read, against what Swift
//! answered (`Tests/Answers/browser`, `BrowserToolbarAnswerTests`).

use overterm_answers::{load, text, texts};
use overterm_browser::tab_row::{self, Fold, Layout, Room, Row, RowPages};
use overterm_browser::toolbar::{self, Action, Menu};
use overterm_browser::url::Url;
use serde_json::{Value, json};

/// A width to six places, as the Swift test writes it: a whole number
/// without a fraction, as Foundation writes one.
fn short(value: f64) -> Value {
    let value = (value * 1e6).round() / 1e6;
    if value.fract() == 0.0 && value.abs() < 1e15 { json!(value as i64) } else { json!(value) }
}

#[test]
fn addresses_read_as_foundation_reads_them() {
    load("browser", "url").check(|input| {
        let Some(url) = Url::parse(input.as_str().unwrap()) else { return Value::Null };
        json!({
            "absolute": url.as_str(), "scheme": url.scheme(), "host": url.host(), "port": url.port(),
            "path": url.path(), "query": url.query(), "fragment": url.fragment(), "isFile": url.is_file(),
            "lastPathComponent": url.last_path_component(),
        })
    });
}

#[test]
fn toolbar_buttons_and_menus() {
    load("browser", "toolbar").check(|input| {
        let order = texts(input, "order");
        let shown: Option<Vec<String>> = input["shown"].as_array().map(|_| texts(input, "shown"));
        let is_shown = |action: Action| match &shown {
            Some(names) => names.iter().any(|it| it == action.name()),
            None => action.shown_by_default(),
        };
        let names = |actions: Vec<Action>| actions.iter().map(|it| it.name()).collect::<Vec<_>>();
        json!({
            "visible": names(toolbar::visible(&order, is_shown)),
            "menuOnly": names(toolbar::menu_only(&order, is_shown)),
        })
    });
    load("browser", "toolbar-actions").check(|input| {
        let name = input.as_str().unwrap();
        if let Some(menu) = name.strip_prefix("menu:") {
            let menu = if menu == "agent" { Menu::Agent } else { Menu::Develop };
            return json!(toolbar::actions_in(menu).iter().map(|it| it.name()).collect::<Vec<_>>());
        }
        let action = Action::from_name(name).unwrap();
        json!({
            "title": action.title(), "toggleKey": action.toggle_key(),
            "shownByDefault": action.shown_by_default(), "menu": action.menu().name(),
        })
    });
}

#[test]
fn tab_row_layout() {
    load("browser", "tab-row-layout").check(|input| {
        let room = Room {
            width: input["width"].as_f64().unwrap(),
            pages: input["pages"].as_u64().unwrap() as usize,
            active: if input.get("rowWidth").is_some() { 2 } else { 0 },
            pinned: Vec::new(),
            row_width: input.get("rowWidth").and_then(Value::as_f64),
        };
        let row = Row::from_name(text(input, "row")).unwrap();
        json!(tab_row::layout(row, Fold::from_name(text(input, "fold")).unwrap(), &room).name())
    });
    let layouts = [
        Layout::Separate,
        Layout::Inline,
        Layout::Folded,
        Layout::Compact,
        Layout::CompactFolded,
        Layout::AddressOnly,
    ];
    load("browser", "tab-row-over").check(|input| {
        if let Some(pages) = input.get("foldTitle") {
            return json!(tab_row::fold_title(pages.as_u64().unwrap() as usize));
        }
        if let Some(width) = input.get("roomForPages") {
            return short(tab_row::room_for_pages(width.as_f64().unwrap()));
        }
        if let Some(pages) = input.get("pagesNeed") {
            return short(tab_row::pages_need(pages.as_u64().unwrap() as usize));
        }
        if let Some(row) = input.get("rowLabel") {
            return json!(Row::from_name(row.as_str().unwrap()).unwrap().label());
        }
        if let Some(fold) = input.get("foldLabel") {
            return json!(Fold::from_name(fold.as_str().unwrap()).unwrap().label());
        }
        let set = layouts.into_iter().find(|it| it.name() == text(input, "layout")).unwrap();
        let pages = match text(input, "pages") {
            "asSet" => RowPages::AsSet,
            "none" => RowPages::None,
            _ => RowPages::Folded,
        };
        let made = tab_row::layout_over(set, pages);
        json!({"layout": made.name(), "restsAsDomain": made.rests_as_domain()})
    });
}

#[test]
fn compact_tabs() {
    load("browser", "compact").check(|input| {
        let pinned: Vec<bool> =
            input["pinned"].as_array().unwrap().iter().map(|it| it.as_bool().unwrap()).collect();
        let plan = tab_row::compact(
            input["width"].as_f64().unwrap(),
            input["pages"].as_u64().unwrap() as usize,
            input["active"].as_i64().unwrap(),
            &pinned,
            Fold::from_name(text(input, "fold")).unwrap(),
        );
        json!({
            "widths": plan.widths.iter().map(|it| short(*it)).collect::<Vec<_>>(),
            "styles": plan.styles.iter().map(|it| it.name()).collect::<Vec<_>>(),
            "folded": plan.folded,
        })
    });
}

#[test]
fn domain_at_rest() {
    load("browser", "domain").check(|input| {
        if let Some(label) = input.get("label") {
            return json!(tab_row::unicode(label.as_str().unwrap()));
        }
        match Url::parse(input.as_str().unwrap()) {
            Some(url) => json!(tab_row::domain(Some(&url))),
            None => Value::Null,
        }
    });
}
