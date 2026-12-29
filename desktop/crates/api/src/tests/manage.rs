//! What the page does to a collection's files, in a folder of the test's own:
//! made, renamed, copied, put in the Trash (the isolated run's), imported,
//! run against a stand-in server.

use gpui::TestAppContext;
use overterm_api::bru::BruFile;

use super::Stage;
use super::server::Server;
use crate::manage::Naming;
use crate::tree::Node;

fn read(stage: &Stage, path: &str) -> BruFile {
    BruFile::parse(&stage.file_text(path))
}

#[gpui::test]
fn a_request_is_named_made_and_opened(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.shown();
    let folder = stage.path("api/users");
    stage.update(|it, window, cx| it.ask_name(Naming::Request(folder), window, cx));
    stage.types("Delete user");
    stage.keys("enter");
    let made = read(&stage, "api/users/Delete user.bru");
    assert_eq!((made.name(), made.seq()), ("Delete user".to_owned(), Some(3)));
    stage.until("listed", |it| it.words().contains(&"Delete user".to_owned()));
    let open = stage.update(|it, _, cx| {
        it.requests.iter().map(|it| it.read(cx).path.clone()).collect::<Vec<_>>()
    });
    assert_eq!(open, [stage.path("api/users/Delete user.bru")], "and opened");
    // A name that is taken is said, nothing written over.
    let folder = stage.path("api/users");
    stage.update(|it, window, cx| it.ask_name(Naming::Request(folder), window, cx));
    stage.types("Delete user");
    stage.keys("enter");
    let said = stage.update(|it, _, _| it.said.clone());
    assert_eq!(said.as_deref(), Some("“Delete user.bru” is already there."));
}

#[gpui::test]
fn a_rename_moves_the_file_and_the_tab_follows(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.shown();
    stage.open("api/health.bru");
    let node = Node::Request(stage.path("api/health.bru"));
    stage.update(|it, window, cx| it.ask_name(Naming::Rename(node), window, cx));
    stage.secondary("a");
    stage.types("Ready");
    stage.keys("enter");
    assert!(!stage.path("api/health.bru").exists());
    assert_eq!(read(&stage, "api/Ready.bru").name(), "Ready", "its meta name the new one");
    let open = stage.update(|it, _, cx| {
        it.requests.iter().map(|it| it.read(cx).path.clone()).collect::<Vec<_>>()
    });
    assert_eq!(open, [stage.path("api/Ready.bru")]);
    // One with an edit not saved isn't renamed under it.
    let request = stage.open("api/Ready.bru");
    stage.request(&request, |it, window, cx| {
        it.edit(|file| crate::form::set_url(file, "{{baseUrl}}/ready"), window, cx)
    });
    let node = Node::Request(stage.path("api/Ready.bru"));
    stage.update(|it, window, cx| it.ask_name(Naming::Rename(node), window, cx));
    stage.secondary("a");
    stage.types("Live");
    stage.keys("enter");
    assert!(stage.path("api/Ready.bru").exists());
    let said = stage.update(|it, _, _| it.said.clone());
    assert_eq!(said.as_deref(), Some("Save it first: it has an edit not saved."));
}

#[gpui::test]
fn a_delete_asks_and_goes_to_the_trash(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.shown();
    stage.open("api/users/list.bru");
    stage.choose(Node::Folder(stage.path("api/users")));
    stage.keys("backspace");
    let asked = stage.confirming().expect("asked");
    assert_eq!(asked.title.as_ref(), "Move “Users” to the Trash?");
    stage.press("say no");
    assert!(stage.path("api/users").exists(), "Cancel leaves it");
    stage.keys("backspace");
    stage.press("say yes");
    assert!(!stage.path("api/users").exists());
    stage.until("read again", |it| it.words() == ["Shop", "Health"]);
    assert!(stage.update(|it, _, _| it.requests.is_empty()), "its open request closed");
}

#[gpui::test]
fn a_copy_and_a_folder_are_made_beside(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.shown();
    let health = stage.path("api/health.bru");
    stage.update(|it, _, cx| it.duplicate(&health, cx));
    assert_eq!(read(&stage, "api/Health copy.bru").name(), "Health copy");
    let root = stage.path("api");
    stage.update(|it, window, cx| it.ask_name(Naming::Folder(root), window, cx));
    stage.types("Orders");
    stage.keys("enter");
    assert_eq!(read(&stage, "api/Orders/folder.bru").name(), "Orders");
    stage.until("listed", |it| it.words().contains(&"Orders".to_owned()));
}

#[gpui::test]
fn a_curl_command_becomes_a_request(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.shown();
    let folder = stage.path("api/users");
    stage.update(|it, window, cx| {
        it.curl(
            &folder,
            "curl -X POST http://127.0.0.1:9/users -H 'X-A: b' -d '{\"a\":1}'",
            window,
            cx,
        )
    });
    let request =
        stage.update(|it, _, _| it.request.and_then(|at| it.requests.get(at).cloned())).unwrap();
    let path = stage.cx.update(|_, cx| request.read(cx).path.clone());
    let file = BruFile::parse(&std::fs::read_to_string(&path).unwrap());
    assert_eq!(file.method(), "POST");
    assert_eq!(file.url(), "http://127.0.0.1:9/users");
    assert_eq!(file.seq(), Some(3), "after the folder's last");
    stage.update(|it, window, cx| it.curl(&folder, "not a command", window, cx));
    let said = stage.update(|it, _, _| it.said.clone()).unwrap();
    assert!(said.starts_with("No cURL command on the clipboard"), "{said}");
}

#[gpui::test]
fn a_checkout_without_a_collection_imports_one(cx: &mut TestAppContext) {
    let mut stage = Stage::with(&[(".git/HEAD", "ref: refs/heads/main\n")], cx);
    stage.toggle();
    let top = stage.folder.path().to_owned();
    stage.update(|it, _, cx| it.set_top(Some(top), cx));
    stage.until("read", |it| it.update(|page, _, _| page.seen == crate::page::Seen::Read));
    assert!(stage.words().is_empty());
    let document = stage.path("openapi.json");
    std::fs::write(
        &document,
        r#"{"openapi":"3.0.0","info":{"title":"Pets","version":"1"},"servers":[{"url":"http://127.0.0.1:9"}],"paths":{"/pets":{"get":{"summary":"List pets"}}}}"#,
    )
    .unwrap();
    let made = stage.update(|it, _, cx| it.import(&document, cx)).expect("imported");
    assert_eq!(made, stage.path("bruno"));
    stage.until("listed", |it| !it.words().is_empty());
    assert_eq!(stage.words()[0], "Pets");
    assert!(stage.words().contains(&"List pets".to_owned()), "{:?}", stage.words());
    let said = stage.update(|it, _, _| it.said.clone()).unwrap();
    assert!(said.starts_with("Imported “Pets”."), "{said}");
    // A second goes beside it, not over it.
    let again = stage.update(|it, _, cx| it.import(&document, cx)).expect("imported again");
    assert_eq!(again, stage.path("bruno-Pets"));
}

#[gpui::test]
fn a_new_collection_in_an_empty_checkout(cx: &mut TestAppContext) {
    let mut stage = Stage::with(&[(".git/HEAD", "ref: refs/heads/main\n")], cx);
    stage.toggle();
    let top = stage.folder.path().to_owned();
    stage.update(|it, _, cx| it.set_top(Some(top), cx));
    stage.until("read", |it| it.update(|page, _, _| page.seen == crate::page::Seen::Read));
    stage.press("new collection");
    stage.types("Mine");
    stage.keys("enter");
    stage.until("listed", |it| it.words() == ["Mine"]);
    assert!(stage.path("bruno/environments/Local.bru").exists());
}

#[gpui::test]
fn a_folder_runs_its_requests(cx: &mut TestAppContext) {
    let server = Server::start();
    let mut stage = Stage::new(cx);
    let base = format!("http://127.0.0.1:{}", server.port);
    std::fs::write(
        stage.path("api/environments/Local.bru"),
        format!("vars {{\n  baseUrl: {base}\n}}\n"),
    )
    .unwrap();
    std::fs::write(
        stage.path("api/users/create.bru"),
        "meta {\n  name: Create user\n  type: http\n  seq: 2\n}\n\npost {\n  url: {{baseUrl}}/missing\n  body: none\n  auth: none\n}\n",
    )
    .unwrap();
    stage.shown();
    let root = stage.path("api");
    stage
        .cx
        .update(|_, cx| stage.hub.update(cx, |it, cx| it.pick(&root, Some("Local".into()), cx)));
    let node = Node::Folder(stage.path("api/users"));
    stage.update(|it, _, cx| it.run(&node, cx));
    let run = stage.update(|it, _, _| it.run.as_ref().map(|it| it.0.clone())).expect("a run");
    stage.until("done", |it| it.cx.update(|_, cx| !run.read(cx).is_running));
    let (passed, failed, report) = stage
        .cx
        .update(|_, cx| (run.read(cx).passed(), run.read(cx).failed(), run.read(cx).report()));
    assert_eq!((passed, failed), (1, 1));
    assert!(report.starts_with("Ran Users: 2 of 2 requests, 1 passed, 1 failed."), "{report}");
    assert_eq!(server.asked().len(), 2);
    // Each result is the request's, as a send's.
    let history = stage.cx.update(|_, cx| stage.hub.read(cx).history.len());
    assert_eq!(history, 2);
    assert!(stage.update(|it, _, _| it.shows_run));
}

/// Of a port in Activity: nothing is written before it has a name.
#[gpui::test]
fn a_request_to_a_port_is_named_first(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.toggle();
    let front = overterm_window::Front { directory: Some(stage.path("api")), file: None };
    // Its checkout isn't read yet.
    stage.update(|it, window, cx| {
        it.look_at(&front, cx);
        it.request_to("http://127.0.0.1:3000".to_owned(), window, cx);
        assert!(it.naming.is_none());
    });
    stage.until("asked for its name", |it| it.update(|it, _, _| it.naming.is_some()));
    stage.types("Orders");
    stage.keys("enter");
    assert_eq!(read(&stage, "api/Orders.bru").url(), "http://127.0.0.1:3000/");
    // Where the environment that is picked has it, by its variable.
    let root = stage.path("api");
    let root = stage.update(|it, _, _| it.collection().map(|it| it.root.clone()).unwrap_or(root));
    stage.hub.clone().update(&mut stage.cx, |it, cx| it.pick(&root, Some("Local".into()), cx));
    stage.update(|it, window, cx| it.request_to("http://127.0.0.1:9".to_owned(), window, cx));
    stage.until("asked again", |it| it.update(|it, _, _| it.naming.is_some()));
    stage.types("Ready");
    stage.keys("enter");
    assert_eq!(read(&stage, "api/Ready.bru").url(), "{{baseUrl}}/");
}

#[gpui::test]
fn a_request_to_a_port_needs_a_collection(cx: &mut TestAppContext) {
    let mut stage = Stage::with(&[(".git/HEAD", "ref: refs/heads/main\n")], cx);
    stage.toggle();
    let front = overterm_window::Front { directory: Some(stage.path("")), file: None };
    stage.update(|it, window, cx| {
        it.look_at(&front, cx);
        it.request_to("http://127.0.0.1:3000".to_owned(), window, cx);
    });
    stage.until("said", |it| it.update(|it, _, _| it.said.is_some()));
    assert!(stage.update(|it, _, _| it.naming.is_none()));
}
