//! What came of a task, saved as a note of the vault.

use overterm_agents::start::{Conversation, Had, Kept};
use overterm_window::Host as _;

use super::*;
use crate::sessions;

#[gpui::test]
fn a_tasks_session_is_saved_as_a_note(cx: &mut TestAppContext) {
    let rig = Rig::new(cx);
    let worktree = rig.begun("cart");
    std::fs::write(worktree.join("cart.rs"), "").unwrap();
    let tab = rig
        .window
        .update(cx, |it, window, cx| {
            it.open_terminal(Some(worktree.clone()), Opening::Here, None, window, cx);
            it.tabs().selected_id().unwrap()
        })
        .unwrap();
    let lines = |cx: &mut TestAppContext| {
        let terminals = |it: &Workspace| -> Vec<_> {
            let tab = it.tabs().get(tab).unwrap();
            it.terminals_in(tab).into_iter().cloned().collect()
        };
        let terminals = rig.reads(cx, terminals);
        let terminals: Vec<_> = terminals.iter().collect();
        cx.update(|cx| rig.editing.tab_lines(tab, &terminals, cx).len())
    };
    assert_eq!(lines(cx), 1, "a tab without an agent offers none");
    let pane = rig.reads(cx, |it| it.front_terminal().unwrap().clone());
    rig.editing.agents.update(cx, |it, cx| {
        let had = Had::Named("0b1c".into());
        let kept = Kept { agent: Agent::Claude, folder: worktree.clone(), had };
        it.goes_on(&pane, kept, Conversation::New, None, cx);
    });
    assert_eq!(lines(cx), 2);

    // Without a vault there is only the panel, which offers one.
    cx.update(|cx| sessions::save(&rig.editing, tab, cx));
    cx.run_until_parked();
    assert_eq!(rig.reads(cx, |it| it.shown_panel().map(|it| it.about().id)), Some("notes"));

    let vault = rig.home.join("vault");
    std::fs::create_dir_all(&vault).unwrap();
    rig.editing.notes.update(cx, |it, cx| it.choose(&vault, cx));
    cx.run_until_parked();
    cx.update(|cx| sessions::save(&rig.editing, tab, cx));
    let front = |it: &Workspace, cx: &App| it.front_item().map(|it| it.file(cx));
    until(cx, "the note is in front", |cx| rig.window.read_with(cx, front).unwrap().is_some());
    let file = rig.window.read_with(cx, front).unwrap().unwrap();
    let text = std::fs::read_to_string(&file).unwrap();
    for part in [
        "agent: Claude\nsession: 0b1c\n",
        "# Fix the cart\n",
        "|feat/cart]]",
        "- `cart.rs` (new, not committed)\n",
        "_No log of Claude was found for this folder._",
    ] {
        assert!(text.contains(part), "{part}\n{text}");
    }
    let note = std::fs::read_to_string(vault.join("Branches/shop/feat-cart.md")).unwrap();
    assert!(note.contains("## Sessions\n\n- [[Sessions/shop/feat-cart "), "{note}");
}
