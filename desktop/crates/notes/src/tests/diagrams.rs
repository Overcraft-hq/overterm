//! What another page holds, drawn into the vault.

use std::path::Path;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use gpui::{Task, TestAppContext};
use overterm_notes::drawing::is_drawn;
use serde_json::Value;

use super::agents::drawer;
use super::stage::{Stage, stage, unchosen};
use crate::panel::NotesPanel;
use crate::{Arrow, Box, Diagram, Diagrams, Draws};

const DATA: &str = ".obsidian/plugins/obsidian-excalidraw-plugin/data.json";
const PLAN: &str = "notes.drawPlan";
/// As long as one is, and nobody's.
const TOKEN: &str = "ghp_0123456789abcdefghijklmnopqrstuvwxyzAB";

fn diagram(boxes: usize) -> Diagram {
    let one = |at: usize| Box {
        id: format!("box-{at}"),
        lines: vec![format!("web {at}"), format!("token {TOKEN}")],
        link: Some(format!("compose.yaml:{TOKEN}")),
    };
    let arrow = Arrow { from: "box-0".into(), to: "box-1".into(), label: Some(TOKEN.into()) };
    Diagram::new(&format!("Plan envs/dev @{TOKEN}"), (0..boxes).map(one).collect(), vec![arrow])
}

type Drawn = Arc<Mutex<Vec<Value>>>;

impl Stage {
    /// The plan is `boxes` of them, and the other pages show nothing.
    fn pages(&mut self, boxes: usize, can_draw: bool) -> Drawn {
        let drawn = Drawn::default();
        let nothing: Draws = Rc::new(|_| Task::ready(Err("There is nothing to draw.".into())));
        let diagrams = Diagrams {
            stack: nothing.clone(),
            plan: Rc::new(move |_| Task::ready(Ok(diagram(boxes)))),
            tree: nothing,
            drawer: can_draw.then(|| drawer(drawn.clone(), Arc::default())),
        };
        let panel = NotesPanel(self.panel(|_, _, cx| cx.entity()));
        self.cx.update(|_, cx| panel.on_diagrams(diagrams, cx));
        drawn
    }
}

fn files(folder: &Path) -> Vec<String> {
    let files = std::fs::read_dir(folder).unwrap().map(|it| it.unwrap().file_name());
    let mut files: Vec<_> = files.map(|it| it.into_string().unwrap()).collect();
    files.sort();
    files
}

/// Where the plugin has its drawings, never over one that is there; and it is opened.
#[gpui::test]
fn what_a_page_shows_is_a_new_drawing_without_its_secrets(cx: &mut TestAppContext) {
    let data = r#"{"folder":"Art"}"#;
    let mut stage = stage(cx, &[(DATA, data), ("Plan.md", "one\n")]);
    let drawn = stage.pages(2, true);
    let mut made = Vec::new();
    for count in 1..=2 {
        stage.runs(PLAN);
        stage.until("it is opened", |it| {
            it.front().is_some_and(|it| it.starts_with("Art/") && !made.contains(&it))
        });
        made.extend(stage.front());
        assert_eq!(files(&stage.top().join("Art")).len(), count);
    }
    for path in &made {
        let text = stage.says(path);
        assert!(path.starts_with("Art/Plan envs") && path.ends_with(".md"), "{path}");
        assert!(is_drawn(path, &text) && !text.contains(TOKEN), "{text}");
        assert!(!path.contains(TOKEN), "{path}");
    }
    let drawn = drawn.lock().unwrap();
    let words = drawn[0].to_string();
    assert!(words.contains("web 1") && words.contains("compose.yaml:"), "{words}");
    assert!(!words.contains(TOKEN), "{words}");
    assert_eq!(stage.says(DATA), data);
    assert_eq!(stage.failed(), None);
}

#[gpui::test]
fn with_nothing_shown_it_says_why_and_writes_nothing(cx: &mut TestAppContext) {
    let mut stage = stage(cx, &[("Plan.md", "one\n")]);
    let drawn = stage.pages(2, true);
    for command in ["notes.drawCompose", "notes.drawKubeTree"] {
        stage.runs(command);
        stage.until("it says why", |it| {
            it.panel(|it, _, _| it.failed.as_deref() == Some("There is nothing to draw."))
        });
        assert!(stage.failed().is_some());
    }
    // The panel away, in the window's corner.
    stage.window(|it, window, cx| it.toggle_sidebar(window, cx));
    stage.runs("notes.drawCompose");
    stage.until("the corner says why", |it| {
        it.window(|it, _, _| it.corner_words().as_deref() == Some("There is nothing to draw."))
    });
    assert!(drawn.lock().unwrap().is_empty());
    assert_eq!(files(stage.top()), ["Plan.md"]);
}

#[gpui::test]
fn without_a_vault_the_panel_offers_one(cx: &mut TestAppContext) {
    let mut stage = unchosen(cx, &[("Plan.md", "one\n")]);
    let drawn = stage.pages(2, true);
    stage.window(|it, window, cx| it.toggle_sidebar(window, cx));
    stage.runs(PLAN);
    assert!(stage.panel(|it, _, _| it.is_shown()));
    assert!(stage.cx.debug_bounds("choose vault").is_some());
    // At a checkout's docs, which aren't the person's vault, it says so.
    let checkout = tempfile::tempdir().unwrap();
    super::stage::put(checkout.path(), "docs/Guide.md", "");
    let top = checkout.path().to_owned();
    stage.panel(|it, _, cx| it.show_docs(Some(top), cx));
    stage.runs(PLAN);
    assert!(stage.failed().unwrap().starts_with("No vault is chosen"));
    assert!(drawn.lock().unwrap().is_empty());
    assert_eq!(files(stage.top()), ["Plan.md"]);
    assert_eq!(files(&checkout.path().join("docs")), ["Guide.md"]);
}

/// On Windows and Linux, for now.
#[gpui::test]
fn where_no_drawing_can_be_made_it_says_so(cx: &mut TestAppContext) {
    let mut stage = stage(cx, &[("Plan.md", "one\n")]);
    stage.pages(2, false);
    stage.runs(PLAN);
    assert!(stage.failed().unwrap().contains("on a Mac only"));
    assert_eq!(files(stage.top()), ["Plan.md"]);
}

#[gpui::test]
fn it_says_that_some_are_left_out(cx: &mut TestAppContext) {
    let mut stage = stage(cx, &[("Plan.md", "one\n")]);
    stage.pages(Diagram::MOST + 1, true);
    stage.runs(PLAN);
    stage.until("it says so", |it| {
        it.panel(|it, _, _| it.failed.as_deref() == Some("Only the first 60 of 61 are drawn."))
    });
}
