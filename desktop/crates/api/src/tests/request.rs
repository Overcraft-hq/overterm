//! A request's form over its file: every edit an edit to the editor's text.

use gpui::{Focusable as _, TestAppContext};

use super::Stage;
use crate::form::Tab;
use crate::request::Shown;

#[gpui::test]
fn a_query_typed_in_the_url_becomes_a_param(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.shown();
    let request = stage.open("api/users/list.bru");
    let url = stage.cx.update(|_, cx| request.read(cx).url.clone());
    stage.cx.update(|window, cx| window.focus(&url.focus_handle(cx), cx));
    stage.cx.run_until_parked();
    stage.keys("cmd-right");
    stage.types("?limit=5");
    let text = stage.text(&request);
    assert!(text.contains("url: {{baseUrl}}/users?limit=5"), "{text}");
    assert!(text.contains("params:query {\n  limit: 5\n}"), "{text}");
    assert!(stage.cx.update(|_, cx| request.read(cx).is_unsaved(cx)), "marked unsaved");
    assert!(!stage.file_text("api/users/list.bru").contains("limit"), "not saved yet");
    // The params' rows say it, and an edit there rewrites the URL.
    let value = stage.cx.update(|_, cx| match &request.read(cx).shown[0] {
        Shown::Rows { rows, .. } => rows[0].value.clone(),
        Shown::Text { .. } => panic!("rows"),
    });
    stage.cx.update(|window, cx| window.focus(&value.focus_handle(cx), cx));
    stage.cx.run_until_parked();
    stage.keys("cmd-right");
    stage.types("0");
    let url_now = stage.cx.update(|_, cx| request.read(cx).url.read(cx).text().to_owned());
    assert_eq!(url_now, "{{baseUrl}}/users?limit=50");
    // ⌘S writes Bruno's file, the blocks it didn't touch as they were.
    stage.keys("cmd-s");
    stage.until("saved", |it| it.file_text("api/users/list.bru").contains("limit=50"));
    let saved = stage.file_text("api/users/list.bru");
    assert!(saved.contains("docs {\n  # Users\n}\n"), "{saved}");
    assert!(
        saved.starts_with("meta {\n  name: List users\n  type: http\n  seq: 1\n}\n"),
        "{saved}"
    );
    assert!(!stage.cx.update(|_, cx| request.read(cx).is_unsaved(cx)));
}

#[gpui::test]
fn the_text_and_the_form_follow_each_other(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.shown();
    let request = stage.open("api/users/create.bru");
    let tab = stage.cx.update(|_, cx| request.read(cx).tab);
    assert_eq!(tab, Tab::Body, "a request with a body opens on it");
    // The method from its menu: the block renamed, nothing else.
    stage.request(&request, |it, window, cx| it.edit(|file| file.set_method("put"), window, cx));
    let text = stage.text(&request);
    assert!(text.contains("put {\n  url: {{baseUrl}}/users"), "{text}");
    // The text typed comes back into the form.
    let editor = stage.cx.update(|_, cx| request.read(cx).editor.clone());
    let changed = text.replace("{{baseUrl}}/users", "{{baseUrl}}/people");
    stage.cx.update(|window, cx| editor.update(cx, |it, cx| it.set_text(changed, window, cx)));
    stage.cx.run_until_parked();
    let url = stage.cx.update(|_, cx| request.read(cx).url.read(cx).text().to_owned());
    assert_eq!(url, "{{baseUrl}}/people");
    // The body's own editor writes its block.
    let body = stage.cx.update(|_, cx| match &request.read(cx).shown[0] {
        Shown::Text { editor, block } => {
            assert_eq!(block, "body:json");
            editor.clone()
        }
        Shown::Rows { .. } => panic!("a text"),
    });
    stage.cx.update(|window, cx| {
        body.update(cx, |it, cx| it.set_text("{\"name\": \"Grace\"}", window, cx))
    });
    stage.cx.run_until_parked();
    let text = stage.text(&request);
    assert!(text.contains("body:json {\n  {\"name\": \"Grace\"}\n}"), "{text}");
    // The source switch shows the text itself.
    stage.press("source");
    assert!(stage.cx.update(|_, cx| request.read(cx).shows_source));
}

#[gpui::test]
fn a_header_added_is_written_in_its_block(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.shown();
    let request = stage.open("api/users/folder.bru");
    let (tab, name) = stage.cx.update(|_, cx| (request.read(cx).tab, request.read(cx).name()));
    assert_eq!((tab, name.as_str()), (Tab::Headers, "Folder Settings"));
    stage.request(&request, |it, window, cx| it.add_row(0, window, cx));
    stage.types("X-Trace");
    let text = stage.text(&request);
    assert!(text.contains("headers {\n  X-Team: shop\n  X-Trace: \n}"), "{text}");
    assert!(text.contains("docs {\n  The users.\n}"), "the docs as they were: {text}");
    // Switched off, it is Bruno's `~`.
    stage.request(&request, |it, window, cx| it.toggle_row(0, 1, window, cx));
    assert!(stage.text(&request).contains("  ~X-Trace: \n"));
    stage.request(&request, |it, window, cx| it.remove_row(0, 1, window, cx));
    assert!(!stage.text(&request).contains("X-Trace"));
}

#[gpui::test]
fn closing_an_unsaved_request_asks(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.shown();
    let request = stage.open("api/health.bru");
    stage.request(&request, |it, window, cx| {
        it.edit(|file| crate::form::set_url(file, "{{baseUrl}}/ready"), window, cx)
    });
    stage.update(|it, window, cx| it.close_request(0, window, cx));
    let asked = stage.confirming().expect("asked");
    assert_eq!(asked.title.as_ref(), "Close “Health” without saving?");
    stage.press("say no");
    assert_eq!(stage.update(|it, _, _| it.requests.len()), 1, "Cancel keeps it");
    stage.update(|it, window, cx| it.close_request(0, window, cx));
    stage.press("say yes");
    assert_eq!(stage.update(|it, _, _| it.requests.len()), 0);
    assert!(stage.file_text("api/health.bru").contains("/health"), "nothing written");
}
