//! A pull request's review note, with a `gh` of the test's own: GitHub is never asked.

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::PathBuf;
use std::rc::Rc;

use gpui::{Modifiers, TestAppContext};
use overterm_github::program::Gh;
use overterm_platform::process::Processes;
use overterm_platform::process::warden::Guard;

use super::stage::{Stage, put, stage};
use crate::reviewed::{Asks, Pull, Pulls};

const NOTE: &str = "Reviews/shop/PR 7.md";

/// A checkout named `shop`, whose pull request 7 is the branch's, and 8 is another.
struct Shop(tempfile::TempDir);

impl Shop {
    fn new(stage: &mut Stage) -> Self {
        let it = Self(tempfile::tempdir().unwrap());
        put(it.0.path(), "shop/main.rs", "");
        stage.git(&it.top(), &["init", "--quiet", "--initial-branch=fix"]);
        let at = it.0.path().display().to_string();
        let script = format!(
            "#!/bin/sh\ncase \"$*\" in\n\
             \"pr view --json number,\"*|\"pr view 7 --json number,\"*) cat '{at}/pull.json' ;;\n\
             \"pr view 7 --json url\"*) cat '{at}/link' ;;\n\
             \"pr comment https://github.com/acme/shop/pull/7 --body-file -\") cat > '{at}/posting'; mv '{at}/posting' '{at}/posted' ;;\n\
             *) echo \"unknown $*\" >&2; exit 1 ;;\nesac\n"
        );
        put(it.0.path(), "gh", &script);
        put(it.0.path(), "link", "https://github.com/acme/shop/pull/7\n");
        let pull = r#"{"number":7,"title":"Round","url":"https://github.com/acme/shop/pull/7",
            "author":{"login":"somebody"},"baseRefName":"main","headRefName":"fix",
            "files":[{"path":"a.rs"}]}"#;
        put(it.0.path(), "pull.json", pull);
        let gh = it.0.path().join("gh");
        fs::set_permissions(&gh, fs::Permissions::from_mode(0o755)).unwrap();
        let processes = Processes::new(Guard::Nobody).unwrap();
        stage.hub.clone().update(&mut stage.cx, |hub, _| {
            let gh = Gh::at(&processes, gh, &hub.platform.environment());
            hub.asks = Some(Asks { gh, processes });
        });
        *stage.handed.checkouts.borrow_mut() = vec![it.top()];
        it.in_front(stage);
        it
    }

    fn top(&self) -> PathBuf {
        self.0.path().canonicalize().unwrap().join("shop")
    }

    fn in_front(&self, stage: &mut Stage) {
        let file = self.top().join("main.rs");
        stage.window(|it, window, cx| it.open_file(&file, window, cx));
        stage.cx.run_until_parked();
    }

    fn posted(&self) -> Option<String> {
        fs::read_to_string(self.0.path().join("posted")).ok()
    }
}

fn posts(stage: &mut Stage) {
    stage.panel(|it, window, cx| it.post_review_note(window, cx));
}

#[gpui::test]
fn a_pull_requests_note_is_made_once(cx: &mut TestAppContext) {
    let mut stage = stage(cx, &[("A.md", "")]);
    let shop = Shop::new(&mut stage);
    stage.panel(|it, window, cx| it.open_review_note(window, cx));
    stage.until("it is open", |it| it.front().as_deref() == Some(NOTE));
    let text = stage.says(NOTE);
    assert!(text.contains("# PR #7: Round\n") && text.contains("- [ ] `a.rs`\n"), "{text}");

    // What was written since stays. The one that the pane shows goes before the branch's.
    put(stage.top(), NOTE, "mine\n");
    shop.in_front(&mut stage);
    put(shop.0.path(), "pull.json", "nothing");
    stage.panel(|it, window, cx| it.open_review_note(window, cx));
    stage.until("it says so", |it| it.failed().is_some_and(|it| it.contains("couldn’t be read")));
    let pull = Pull { checkout: shop.top(), number: 8 };
    let pulls = Pulls { shown: Rc::new(move |_| Some(pull.clone())), sent: Rc::new(|_| ()) };
    stage.panel(|it, window, cx| {
        it.pulls = Some(pulls);
        it.open_review_note(window, cx);
    });
    stage.until("that one was asked for", |it| {
        it.failed().is_some_and(|it| it.contains("unknown pr view 8"))
    });
    assert_eq!(stage.says(NOTE), "mine\n");
}

#[gpui::test]
fn a_note_is_posted_as_it_was_shown_or_not_at_all(cx: &mut TestAppContext) {
    let link = "https://github.com/acme/shop/pull/7";
    let note = format!("---\npr: 7\nurl: {link}\n---\n# Fine\n\nbut for one thing\n");
    let mut stage = stage(cx, &[(NOTE, &note), ("A.md", "")]);
    let shop = Shop::new(&mut stage);
    posts(&mut stage);
    stage.until("the file isn’t a note", |it| it.failed().is_some());

    let file = stage.top().join(NOTE);
    stage.window(|it, window, cx| it.open_file(&file, window, cx));
    stage.cx.run_until_parked();
    let is_asked = |it: &mut Stage| it.window(|it, _, cx| it.confirmation(cx).is_some());
    posts(&mut stage);
    stage.until("it asks", is_asked);
    let (title, lines) = stage.window(|it, _, cx| {
        let it = it.confirmation(cx).unwrap();
        (it.title.to_string(), it.lines.join("\n"))
    });
    assert_eq!(title, "Post this note as a comment on acme/shop#7?");
    assert_eq!(lines, "# Fine\n\nbut for one thing");
    stage.cx.simulate_keystrokes("escape");
    stage.cx.run_until_parked();
    assert!(!is_asked(&mut stage) && shop.posted().is_none());

    posts(&mut stage);
    stage.until("it asks again", is_asked);
    // Not what is written while the question stands.
    stage.type_in(NOTE, "something else");
    let yes = stage.cx.debug_bounds("say yes").expect("a yes").center();
    stage.cx.simulate_click(yes, Modifiers::none());
    stage.until("it is sent", |_| shop.posted().is_some());
    assert_eq!(shop.posted().unwrap(), "# Fine\n\nbut for one thing");

    // The checkout's own 7 is another repository's.
    fs::remove_file(shop.0.path().join("posted")).unwrap();
    stage.type_in(NOTE, &note);
    put(shop.0.path(), "link", "https://github.com/other/shop/pull/7\n");
    posts(&mut stage);
    stage.until("it says so", |it| it.failed().is_some_and(|it| it.contains("isn’t the one")));
    assert!(!is_asked(&mut stage) && shop.posted().is_none());
}
