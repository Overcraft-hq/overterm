//! A paste where only a picture was copied.

use std::time::Duration;

use gpui::{ClipboardEntry, ClipboardItem, ExternalPaths, Image, ImageFormat, TestAppContext};

use super::support::Stage;

fn picture() -> ClipboardItem {
    ClipboardItem::new_image(&Image::from_bytes(ImageFormat::Png, vec![1, 2, 3]))
}

/// What a pane that runs `command` gets of a paste.
fn pasted(command: Option<&str>, copied: ClipboardItem, cx: &mut TestAppContext) -> String {
    let mut stage = Stage::new(cx, 1);
    let tab = stage.ids()[0];
    if let Some(command) = command {
        stage.feed(tab, &format!("\x1b]133;C;cmdline_url={command}\x07"));
        stage.cx.executor().advance_clock(Duration::from_secs(1));
        stage.cx.run_until_parked();
    }
    let pane = stage.pane(tab);
    stage.cx.update(|window, cx| {
        pane.update(cx, |it, cx| {
            it.copied(copied);
            it.paste(window, cx);
        });
    });
    stage.cx.run_until_parked();
    String::from_utf8(stage.cx.update(|_, cx| pane.read(cx).written())).unwrap()
}

#[gpui::test]
fn an_agent_is_told_to_read_it_itself(cx: &mut TestAppContext) {
    assert_eq!(pasted(Some("codex"), picture(), cx), "\x16");
}

#[gpui::test]
fn claude_code_is_told_by_its_own_key(cx: &mut TestAppContext) {
    let key = if cfg!(windows) { "\x1bv" } else { "\x16" };
    assert_eq!(pasted(Some("claude"), picture(), cx), key);
}

/// To a shell the key means that the next one is taken as it is, to `vim` a block.
#[gpui::test]
fn nothing_else_gets_a_key(cx: &mut TestAppContext) {
    for command in [None, Some("vim"), Some("opencode"), Some("sudo%20claude")] {
        assert_eq!(pasted(command, picture(), cx), "", "{command:?}");
    }
}

#[gpui::test]
fn what_can_be_typed_is_typed(cx: &mut TestAppContext) {
    let mut both = picture();
    both.entries.extend(ClipboardItem::new_string("words".into()).entries);
    assert_eq!(pasted(Some("claude"), both, cx), "words");
    let paths = ExternalPaths([std::path::PathBuf::from("a.png")].into_iter().collect());
    let mut file = picture();
    file.entries.push(ClipboardEntry::ExternalPaths(paths));
    assert_eq!(pasted(Some("claude"), file, cx), "a.png");
}
