//! A variable that another page has, into an environment of the checkout's collection.

use gpui::TestAppContext;

use super::Stage;

const LOCAL: &str = "api/environments/Local.bru";
const STAGING: &str = "api/environments/Staging.bru";

impl Stage {
    fn adds(&mut self, name: &str) {
        let (checkout, name) = (self.path(""), name.to_owned());
        self.cx.update(|window, cx| {
            crate::add_variable(checkout, name, "http://127.0.0.1:18080".into(), window, cx);
        });
    }

    fn says(&mut self) -> Option<String> {
        self.update(|it, _, _| it.said.clone())
    }
}

#[gpui::test]
fn a_variable_is_written_once_the_person_says_so(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    let before = (stage.file_text(LOCAL), stage.file_text(STAGING));
    stage.adds("webUrl");
    stage.until("it asks", |it| it.confirming().is_some());
    let asks = stage.confirming().unwrap();
    assert_eq!(asks.title, "Add webUrl to the Local environment?");
    assert_eq!(asks.lines[0], "webUrl = http://127.0.0.1:18080");
    stage.keys("escape");
    assert_eq!(stage.file_text(LOCAL), before.0, "a no writes nothing");

    stage.adds("webUrl");
    stage.until("it asks again", |it| it.confirming().is_some());
    stage.keys("enter");
    stage.until("it is written", |it| it.says().is_some());
    let wanted = "vars {\n  baseUrl: http://127.0.0.1:9\n  webUrl: http://127.0.0.1:18080\n}\n";
    assert_eq!(stage.file_text(LOCAL), wanted);

    stage.adds("baseUrl");
    stage.until("it asks of one that is there", |it| it.confirming().is_some());
    let says = stage.confirming().unwrap().lines.iter().any(|it| it.contains("in place of"));
    assert!(says, "another value goes");
    stage.keys("escape");

    // The picked one, and never over a secret of that name.
    let root = stage.path("api");
    stage.hub.update(&mut stage.cx, |it, cx| it.pick(&root, Some("Staging".into()), cx));
    stage.adds("token");
    stage.until("it asks of Staging", |it| it.confirming().is_some());
    assert!(stage.confirming().unwrap().title.contains("Staging"));
    stage.keys("enter");
    stage.until("it is refused", |it| it.says().is_some_and(|it| it.contains("is a secret")));
    assert_eq!(stage.file_text(STAGING), before.1);
}

#[gpui::test]
fn a_checkout_without_a_collection_is_said(cx: &mut TestAppContext) {
    let mut stage = Stage::with(&[(".git/HEAD", "ref: refs/heads/main\n")], cx);
    stage.adds("webUrl");
    stage.until("it is said", |it| it.says().is_some_and(|it| it.contains("No API collection")));
    assert!(stage.confirming().is_none());
}
