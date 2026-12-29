//! The note of the branch in front, said by the window whichever panel it shows.

use std::path::Path;
use std::rc::Rc;

use gpui::{App, Modifiers, TestAppContext};
use overterm_notes::session::{Cost, Session};
use overterm_window::Checkout;

use super::stage::{Stage, put, stage, unchosen, wishes};
use crate::hub::{Notes, Wishes};
use crate::session::Told;

const NOTE: &str = "Branches/shop/fix-tax.md";

/// A file of `shop` in front, on `branch`.
fn on(stage: &mut Stage, branch: &str) -> tempfile::TempDir {
    let shop = tempfile::tempdir().unwrap();
    put(shop.path(), "shop/a.rs", "");
    goes_on(stage, &shop, branch);
    let file = shop.path().join("shop/a.rs");
    stage.window(|it, window, cx| it.open_file(&file, window, cx));
    stage.cx.run_until_parked();
    shop
}

fn goes_on(stage: &Stage, shop: &tempfile::TempDir, branch: &str) {
    let on = Checkout {
        top: shop.path().join("shop"),
        branch: Some(branch.to_owned()),
        repository: Some("shop".into()),
    };
    for tell in stage.handed.tells.borrow().iter() {
        let _ = tell.unbounded_send(Some(on.clone()));
    }
    *stage.handed.on.borrow_mut() = Some(on);
}

/// What the button at the strip's end says.
fn says(stage: &mut Stage) -> Option<String> {
    let view = stage.window(|it, window, cx| it.describe(window, cx));
    view.find("strip.branchNote").map(|it| it.text.clone())
}

#[gpui::test]
fn the_strip_says_that_the_branch_has_a_note(cx: &mut TestAppContext) {
    let mut stage = unchosen(cx, &[(NOTE, "- [ ] round\n- [x] name\n- [ ] ask\n"), ("A.md", "")]);
    // The notes aren't the panel on screen.
    stage.window(|it, window, cx| it.toggle_sidebar(window, cx));
    let shop = on(&mut stage, "fix/tax");
    assert_eq!(says(&mut stage), None, "no vault is chosen");
    let chosen = wishes(stage.top());
    stage.hub.clone().update(&mut stage.cx, |it, cx| it.set(chosen.clone(), cx));
    let two = |it: &mut Stage| says(it).as_deref() == Some("Branch note — 2 open tasks");
    stage.until("it is said", two);
    let vault = stage.hub.read_with(&stage.cx, |it, _| it.vault()).unwrap();
    assert_eq!(
        vault.read_with(&stage.cx, |it, _| it.reads),
        0,
        "only the branches' notes are read"
    );

    // As another program changes it.
    put(stage.top(), NOTE, "- [ ] round\n");
    stage.until("one is done", |it| says(it).as_deref() == Some("Branch note — 1 open task"));

    let button = stage.cx.debug_bounds("branch note").expect("drawn").center();
    stage.cx.simulate_click(button, Modifiers::none());
    stage.until("it is open", |it| it.front().as_deref() == Some(NOTE));

    let file = shop.path().join("shop/a.rs");
    stage.window(|it, window, cx| it.open_file(&file, window, cx));
    goes_on(&stage, &shop, "main");
    stage.until("that one has none", |it| says(it).is_none());
    goes_on(&stage, &shop, "fix/tax");
    stage.until("it is said again", |it| says(it).is_some());
    let hidden = Wishes { in_strip: false, ..chosen };
    stage.hub.clone().update(&mut stage.cx, |it, cx| it.set(hidden, cx));
    stage.cx.run_until_parked();
    assert_eq!(says(&mut stage), None, "the person wants no button");
    let note = stage.window(|it, _, cx| it.branch_note("shop", "fix/tax", cx));
    assert!(note.is_some(), "for the other places");
}

/// A vault without the folder has nothing to follow; the first note that is made there
/// is known at once.
#[gpui::test]
fn the_first_note_of_a_branch_is_known_as_it_is_made(cx: &mut TestAppContext) {
    let mut stage = stage(cx, &[("A.md", "")]);
    let shop = on(&mut stage, "fix/tax");
    stage.git(&shop.path().join("shop"), &["init", "--quiet", "--initial-branch=fix/tax"]);
    assert_eq!(says(&mut stage), None);
    stage.panel(|it, window, cx| it.open_branch_note(window, cx));
    stage.until("it is open", |it| it.front().as_deref() == Some(NOTE));
    // Back in the checkout, which the note's own tab isn't in.
    let file = shop.path().join("shop/a.rs");
    stage.window(|it, window, cx| it.open_file(&file, window, cx));
    stage.until("it is said", |it| says(it).as_deref() == Some("Branch note — open it"));
}

/// For an agent that begins on the branch: from the text that is there now.
#[gpui::test]
fn a_branchs_note_has_a_brief(cx: &mut TestAppContext) {
    let note = "---\nrepo: shop\n---\n# fix/tax\n\nWhy.\n\n## Brief\n\nRound half up.\n\n## Log\n";
    let stage = stage(cx, &[(NOTE, note), ("Branches/shop/empty.md", "# empty\n")]);
    let brief = |branch: &str| {
        let brief = stage.hub.read_with(&stage.cx, |it, cx| it.brief("shop", branch, cx));
        stage.cx.foreground_executor().block_test(brief)
    };
    assert_eq!(brief("fix/tax").as_deref(), Some("Round half up."));
    assert_eq!(brief("empty"), None);
    assert_eq!(brief("other"), None);
}

/// Always a note of its own, with a line in the branch's note: in its file, or in its text
/// where it is open.
#[gpui::test]
fn a_session_is_saved_beside_its_branchs_note(cx: &mut TestAppContext) {
    let mut stage = stage(cx, &[(NOTE, "# fix/tax\n\n## Log\n")]);
    let shop = tempfile::tempdir().unwrap();
    put(shop.path(), "shop/a.rs", "one\n");
    let top = shop.path().join("shop");
    stage.git(&top, &["init", "--quiet", "--initial-branch=main"]);
    stage.git(&top, &["add", "."]);
    stage.git(&top, &["commit", "--quiet", "-m", "First"]);
    stage.git(&top, &["switch", "--quiet", "-c", "fix/tax"]);
    put(&top, "a.rs", "one\ntwo\n");
    stage.git(&top, &["commit", "--quiet", "-am", "Round half up"]);
    put(&top, "new.rs", "");
    let token = format!("ghp_{}", "a1B2".repeat(9));
    let saves = |stage: &mut Stage| {
        let session = Session {
            task: format!("Fix the tax\nwith {token}"),
            agent: Some("Claude Code".into()),
            cost: Cost::NotFound,
            ..Session::default()
        };
        let told = Told { folder: top.clone(), base: None, session };
        let (hub, open) = (stage.hub.clone(), stage.open.clone());
        let changes = Rc::new(move |file: &Path, change: &dyn Fn(&str) -> String, _: &mut App| {
            let mut open = open.borrow_mut();
            let Some(text) = open.get_mut(file) else { return false };
            *text = change(text);
            true
        });
        let saved = stage.cx.update(|_, cx| Notes::save_session(&hub, told, changes, cx));
        stage.cx.foreground_executor().block_test(saved).unwrap()
    };
    let file = saves(&mut stage);
    let path = file.strip_prefix(
        stage.hub.read_with(&stage.cx, |it, cx| it.vault().unwrap().read(cx).root().to_owned()),
    );
    let path = path.unwrap().to_string_lossy().replace('\\', "/");
    assert!(path.starts_with("Sessions/shop/fix-tax "), "{path}");
    let text = stage.says(&path);
    for line in [
        "# Fix the tax",
        "Branch [[Branches/shop/fix-tax|fix/tax]] from `main`",
        "2 files · +1 −0 against `main`, uncommitted changes included",
        "- `new.rs` (new, not committed)",
    ] {
        assert!(text.lines().any(|it| it == line), "{line}\n{text}");
    }
    assert!(text.contains(" Round half up\n") && !text.contains(&token), "{text}");
    let note = stage.says(NOTE);
    assert!(
        note.starts_with("# fix/tax\n\n## Log\n\n## Sessions\n\n- [[Sessions/shop/fix-tax "),
        "{note}"
    );
    assert!(note.ends_with("]] — Claude Code · 1 commit · 2 files\n"), "{note}");

    // Open, with something that isn't saved.
    let root = file.ancestors().nth(3).unwrap();
    stage.open.borrow_mut().insert(root.join(NOTE), "mine\n".into());
    let other = saves(&mut stage);
    assert_ne!(other, file);
    assert!(file.exists() && other.exists());
    assert_eq!(stage.says(NOTE), note);
    let open = stage.open.borrow()[&root.join(NOTE)].clone();
    assert!(open.starts_with("mine\n\n## Sessions\n\n- [["), "{open}");
}
