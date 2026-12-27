//! The commit of the caret's line, shown whole.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};

use super::blamed::rests;
use super::changes::{dispatch, text};
use super::marks::{BEFORE, NAME};
use super::navigating::Checkout;
use super::select;
use super::serving::until;
use crate::commit_card::Page;
use crate::{EditorEvent, EditorPane};

const MESSAGE: &str = "Count to six\n\nUntil now it went to five.\n\nCloses nothing.";

fn committed() -> Option<Checkout> {
    let checkout = Checkout::new()?;
    std::fs::write(checkout.file(NAME), BEFORE).unwrap();
    checkout.git(&["add", "--all"]).unwrap();
    let author = "Ada Byte <ada@example.test>";
    checkout.git(&["commit", "--quiet", "--author", author, "--message", MESSAGE]).unwrap();
    Some(checkout)
}

/// Both of git's answers are there.
fn is_told(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) -> (String, String, Page) {
    until("git has told", cx, |cx| {
        let card = pane.read_with(cx, |pane, _| pane.carded());
        card.is_some_and(|(told, page)| told.is_some() && page.is_some())
    });
    let (told, page) = pane.read_with(cx, |pane, _| pane.carded()).unwrap();
    let told = told.unwrap();
    (told.message, told.author, page.unwrap())
}

fn is_there(pane: &Entity<EditorPane>, cx: &VisualTestContext) -> bool {
    pane.read_with(cx, |pane, _| pane.carded().is_some())
}

fn click(on: &'static str, cx: &mut VisualTestContext) {
    let at = cx.debug_bounds(on).unwrap_or_else(|| panic!("no {on}")).center();
    cx.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
}

#[gpui::test]
fn all_that_the_commit_says(cx: &mut TestAppContext) {
    let Some(checkout) = committed() else { return };
    let (pane, cx) = checkout.open(NAME, checkout.options(), cx);
    // Before git has said whose line it is there is nothing to show.
    dispatch("editor.showCommit", cx);
    assert!(!is_there(&pane, cx));
    select(&pane, &[0..0], cx);
    rests(&pane, cx);
    click("blame", cx);
    let (message, author, page) = is_told(&pane, cx);
    assert_eq!((&*message, &*author), (MESSAGE, "Ada Byte"));
    assert_eq!(page, Page::None, "it has no remote");
    // The hash, all of it.
    click("copy the hash", cx);
    let id = checkout.git(&["rev-parse", "HEAD"]).unwrap();
    let copied = cx.update(|_, cx| cx.read_from_clipboard()).unwrap().text().unwrap();
    assert_eq!(copied, id.trim());
    // It has the keyboard, and gives it back.
    cx.simulate_keystrokes("escape");
    assert!(!is_there(&pane, cx));
    cx.simulate_input("x");
    assert!(text(&pane, cx).starts_with('x'));
    // A line that is in no commit has none.
    rests(&pane, cx);
    dispatch("editor.showCommit", cx);
    assert!(!is_there(&pane, cx));
}

/// By a press where it was opened, or anywhere else.
#[gpui::test]
fn it_is_put_away(cx: &mut TestAppContext) {
    let Some(checkout) = committed() else { return };
    let (pane, cx) = checkout.open(NAME, checkout.options(), cx);
    select(&pane, &[0..0], cx);
    rests(&pane, cx);
    click("blame", cx);
    assert!(is_there(&pane, cx));
    click("commit", cx);
    assert!(is_there(&pane, cx), "a press on it is none beside it");
    click("blame", cx);
    assert!(!is_there(&pane, cx));
    click("blame", cx);
    assert!(is_there(&pane, cx));
    let at = cx.debug_bounds("commit").unwrap().origin - gpui::point(gpui::px(0.), gpui::px(30.));
    cx.simulate_click(at, Modifiers::none());
    assert!(!is_there(&pane, cx));
    // The press after that opens it again. The other one took the caret elsewhere.
    select(&pane, &[0..0], cx);
    rests(&pane, cx);
    click("blame", cx);
    assert!(is_there(&pane, cx));
    // With another window it goes.
    pane.update_in(cx, |pane, window, cx| pane.leave_window(window, cx));
    assert!(!is_there(&pane, cx));
}

#[gpui::test]
fn its_page_once_it_was_pushed(cx: &mut TestAppContext) {
    let Some(checkout) = committed() else { return };
    // Nobody is asked: there is no such place.
    let remote = "https://bot:made-up@github.com/acme/no-such-shop.git";
    checkout.git(&["remote", "add", "origin", remote]).unwrap();
    let (pane, cx) = checkout.open(NAME, checkout.options(), cx);
    let heard = Rc::new(RefCell::new(Vec::new()));
    let hears = heard.clone();
    cx.update(|_, cx| {
        let hears = move |_, event: &EditorEvent, _: &mut gpui::App| {
            if let EditorEvent::Link(address) = event {
                hears.borrow_mut().push(address.to_string());
            }
        };
        cx.subscribe(&pane, hears).detach();
    });
    select(&pane, &[0..0], cx);
    rests(&pane, cx);
    dispatch("editor.showCommit", cx);
    assert_eq!(is_told(&pane, cx).2, Page::NotPushed);
    dispatch("editor.showCommit", cx);
    assert!(!is_there(&pane, cx));
    checkout.git(&["update-ref", "refs/remotes/origin/main", "HEAD"]).unwrap();
    dispatch("editor.showCommit", cx);
    let id = checkout.git(&["rev-parse", "HEAD"]).unwrap();
    let address = format!("https://github.com/acme/no-such-shop/commit/{}", id.trim());
    assert_eq!(is_told(&pane, cx).2, Page::At("GitHub".into(), address.clone().into()));
    click("open the commit", cx);
    assert_eq!(heard.take(), [address]);
    assert!(!is_there(&pane, cx));
}
