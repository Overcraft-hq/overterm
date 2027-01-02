//! My Requests where the tab is in no checkout; what a checkout offers to
//! import — a document in it, one a port of the tab serves (a stand-in on
//! 127.0.0.1) —; ⌘K's rows of the collection read.

use std::io::{BufRead as _, BufReader, Write as _};
use std::net::TcpListener;
use std::sync::Arc;

use gpui::TestAppContext;
use overterm_window::{Front, Panel as _};

use super::Stage;
use crate::drafts::Draft;
use crate::manage::Verb;
use crate::tree::Node;

const PETS: &str = r#"{"openapi":"3.0.0","info":{"title":"Pets","version":"1"},"paths":{"/pets":{"get":{"summary":"List pets"}}}}"#;

/// A server answering `/openapi.json` with `PETS`, anything else 404.
fn serving() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                let _ = reader.read_line(&mut line);
                loop {
                    let mut header = String::new();
                    if reader.read_line(&mut header).unwrap_or(0) == 0 || header == "\r\n" {
                        break;
                    }
                }
                let (status, body) = if line.starts_with("GET /openapi.json ") {
                    ("200 OK", PETS)
                } else {
                    ("404 Not Found", "")
                };
                let answer = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(answer.as_bytes());
            });
        }
    });
    port
}

#[gpui::test]
fn a_tab_in_no_checkout_has_my_requests(cx: &mut TestAppContext) {
    let mut stage = Stage::with(&[], cx);
    stage.toggle();
    stage.update(|it, _, cx| it.set_top(None, cx));
    stage.until("read", |it| it.update(|page, _, _| !page.collections.is_empty()));
    let (name, personal) = stage
        .update(|page, _, _| (page.collections[0].name.clone(), page.collections[0].is_personal));
    assert_eq!((name.as_str(), personal), ("My Requests", true));
    let root = stage.update(|page, _, _| page.collections[0].root.clone());
    assert!(!root.starts_with(stage.path("")), "in Overterm's folder: {root:?}");
    assert!(root.join("environments/Local.bru").exists());
    // A new request of yours starts blank, for a URL typed whole.
    stage.update(|it, window, cx| it.act(Verb::Draft(root.clone(), Draft::Http), window, cx));
    let request = stage.update(|it, _, _| it.requests[0].clone());
    stage.until("read", |it| it.cx.update(|_, cx| request.read(cx).is_read(cx)));
    assert!(
        stage.text(&request).contains("url: \n") || !stage.text(&request).contains("{{baseUrl}}")
    );
}

#[gpui::test]
fn what_a_checkout_offers_is_offered_and_imported(cx: &mut TestAppContext) {
    let port = serving();
    let mut stage = Stage::new(cx);
    std::fs::write(stage.path("openapi.json"), PETS).unwrap();
    stage.cx.update(|_, cx| {
        stage.hub.update(cx, |it, _| it.set_ports(Arc::new(move |_| vec![port])));
    });
    stage.shown();
    stage.until("found", |it| it.update(|page, _, _| page.found.len() == 2));
    let titles =
        stage.update(|page, _, _| page.found.iter().map(|it| it.title()).collect::<Vec<_>>());
    assert!(titles[0].contains("Pets"), "the server first: {titles:?}");
    assert_eq!(titles[1], "OpenAPI: openapi.json");
    let root = stage.path("api");
    let verbs = stage.update(|page, _, _| page.more_verbs(&Node::Collection(root.clone())));
    let (_, server) = verbs
        .into_iter()
        .find(|(label, _)| label.starts_with("Import ") && label.contains("Pets"))
        .unwrap();
    stage.update(|page, window, cx| page.act(server, window, cx));
    stage.until("imported", |it| it.path("api/Pets/List pets.bru").exists());
    // ⌘K: the requests read already, and the environments to switch to.
    let page = stage.page();
    let rows = stage.cx.update(|_, cx| {
        let panel = crate::panel::ApiPanel(page.clone());
        panel.rows(&Front::default(), cx).expect("rows")
    });
    let rows = futures::executor::block_on(rows);
    let titles: Vec<String> = rows.iter().map(|it| it.title.to_string()).collect();
    assert!(titles.contains(&"GET List users".to_owned()), "{titles:?}");
    assert!(titles.contains(&"Switch Environment to Local".to_owned()), "{titles:?}");
    let row = rows
        .iter()
        .find(|it| it.title.as_ref() == "Switch Environment to Staging")
        .unwrap()
        .clone();
    stage.cx.update(|window, cx| row.run(window, cx));
    stage.cx.run_until_parked();
    let picked = stage.cx.update(|_, cx| {
        let collection = page.read(cx).collections[0].clone();
        stage.hub.read(cx).environment(&collection)
    });
    assert_eq!(picked.as_deref(), Some("Staging"));
}
