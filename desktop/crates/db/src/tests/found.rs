//! Found Here over a finder made by the test: what the app's Docker does —
//! the list read only while the page shows, a row's connection from its
//! container — answered here. No engine is reached.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{Task, TestAppContext};
use overterm_database::connection::{Connection, Kind};
use overterm_database::found::{FoundDatabase, State};
use overterm_database::guess::{Guess, UNSAVED_ID};

use super::{Stage, sqlite};
use crate::Finds;

fn found(id: &str, name: &str, state: State) -> FoundDatabase {
    FoundDatabase {
        id: id.into(),
        name: name.into(),
        kind: Kind::Postgres,
        title: "PostgreSQL".into(),
        state,
        folders: Vec::new(),
        address: None,
        origin: None,
    }
}

#[gpui::test]
fn found_databases_are_listed_while_the_page_shows_and_open_the_form(cx: &mut TestAppContext) {
    let mut stage = Stage::new(vec![sqlite("1", "Shop", "shop.db")], cx);
    let wanted: Rc<RefCell<Vec<bool>>> = Rc::default();
    let heard = wanted.clone();
    let finds = Finds {
        shows: Rc::new(move |is_shown, _| heard.borrow_mut().push(is_shown)),
        opens: Rc::new(|id, _| {
            Task::ready(match id.as_str() {
                "c1" => {
                    let mut connection = Connection::new(UNSAVED_ID, "orders-db", Kind::Postgres);
                    connection.host = "127.0.0.1".into();
                    connection.port = Some(5433);
                    Ok(Guess { connection, password: Some("pw".into()), note: None })
                }
                _ => Err("orders-cache isn't running: start it first.".into()),
            })
        }),
    };
    let hub = stage.hub.clone();
    stage.cx.update(|_, cx| hub.update(cx, |it, cx| it.set_finds(finds, cx)));
    assert!(wanted.borrow().is_empty(), "nothing read while no page shows");
    stage.toggle();
    assert_eq!(*wanted.borrow(), [true], "read once the page shows");
    let list =
        vec![found("c2", "orders-cache", State::Stopped), found("c1", "orders-db", State::Running)];
    stage.cx.update(|_, cx| hub.update(cx, |it, cx| it.set_found(list, cx)));
    stage.cx.run_until_parked();
    let words = stage.words();
    assert_eq!(words[..3], ["Found Here", "orders-db", "orders-cache"], "running ones first");
    // A stopped one says why.
    stage.update(|it, window, cx| it.press_found("c2", window, cx));
    stage.until("said", |it| {
        it.update(|page, _, _| page.said.clone()).is_some_and(|it| it.contains("isn't running"))
    });
    // A running one: the form, filled in.
    stage.update(|it, window, cx| it.press_found("c1", window, cx));
    stage.until("the form", |it| it.sheet().is_some());
    // Hidden: nothing more is read, and nothing listed.
    stage.toggle();
    assert_eq!(wanted.borrow().last(), Some(&false));
    assert!(stage.cx.update(|_, cx| hub.read(cx).found.is_empty()));
}
