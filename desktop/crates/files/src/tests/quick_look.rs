//! The panel's part of a preview, with a system that puts nothing on the screen.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use futures::channel::mpsc::UnboundedSender;
use gpui::{TestAppContext, Window};
use overterm_quick_look::Arrow;

use super::panel::{Stage, stage};

thread_local! {
    /// What is shown and who is told; a test has a thread of its own.
    static SHOWN: RefCell<Option<(PathBuf, UnboundedSender<Arrow>)>> = const { RefCell::new(None) };
}

// In place of `overterm_quick_look`.

pub struct Place;

impl Place {
    #[expect(clippy::unnecessary_wraps, reason = "as the system's")]
    pub fn of(_: &Window) -> Option<Self> {
        Some(Self)
    }
}

pub fn show(path: &Path, _: &Place, tell: UnboundedSender<Arrow>) -> bool {
    SHOWN.replace(Some((path.to_owned(), tell)));
    true
}

pub fn change(path: &Path) {
    SHOWN.with_borrow_mut(|it| path.clone_into(&mut it.as_mut().unwrap().0));
}

pub fn is_shown() -> bool {
    SHOWN.with_borrow(Option::is_some)
}

pub fn close() {
    SHOWN.replace(None);
}

fn shown(stage: &mut Stage) -> Option<String> {
    stage.cx.run_until_parked();
    let path = SHOWN.with_borrow(|it| it.as_ref().map(|it| it.0.clone()))?;
    Some(path.strip_prefix(stage.folder.path()).unwrap().to_str().unwrap().to_owned())
}

fn press_in_it(stage: &mut Stage, arrow: Arrow) {
    SHOWN.with_borrow(|it| it.as_ref().unwrap().1.unbounded_send(arrow).unwrap());
    stage.cx.run_until_parked();
}

#[gpui::test]
fn space_shows_the_selected_row(cx: &mut TestAppContext) {
    let mut stage = stage(cx, &["src/main", "readme", "todo"]);
    stage.until_rows(&["src", "readme", "todo"]);
    stage.select("readme");
    assert_eq!(shown(&mut stage), None);
    stage.cx.simulate_keystrokes("space");
    assert_eq!(shown(&mut stage).as_deref(), Some("readme"));
    // The keys pressed in the preview, then in the list with the preview beside it.
    press_in_it(&mut stage, Arrow::Down);
    assert_eq!(shown(&mut stage).as_deref(), Some("todo"));
    stage.cx.simulate_keystrokes("home");
    assert_eq!(shown(&mut stage).as_deref(), Some("src"));
    press_in_it(&mut stage, Arrow::Right);
    stage.until_rows(&["src", " main", "readme", "todo"]);
    stage.click(3, 1);
    assert_eq!(shown(&mut stage).as_deref(), Some("todo"));
    // The file that was pressed is open and has the keys; back to the list.
    stage.select("todo");
    stage.cx.simulate_keystrokes("space");
    assert_eq!(shown(&mut stage), None);
    // Nothing comes up by itself.
    stage.cx.simulate_keystrokes("up");
    assert_eq!(shown(&mut stage), None);
}

#[gpui::test]
fn it_goes_with_the_list(cx: &mut TestAppContext) {
    let mut stage = stage(cx, &["readme"]);
    stage.until_rows(&["readme"]);
    stage.select("readme");
    stage.cx.simulate_keystrokes("space");
    assert!(shown(&mut stage).is_some());
    stage.window(|it, window, cx| it.toggle_sidebar(window, cx));
    assert_eq!(shown(&mut stage), None);
}

#[gpui::test]
fn another_lists_preview_is_left_alone(cx: &mut TestAppContext) {
    let mut stage = stage(cx, &["one", "two"]);
    stage.until_rows(&["one", "two"]);
    stage.select("one");
    stage.cx.simulate_keystrokes("space");
    assert!(shown(&mut stage).is_some());
    // Another window's list has the one panel now.
    let (tell, _hears) = futures::channel::mpsc::unbounded();
    show(&stage.folder.path().join("other"), &Place, tell);
    stage.cx.run_until_parked();
    stage.cx.simulate_keystrokes("down");
    assert_eq!(shown(&mut stage).as_deref(), Some("other"));
}

#[gpui::test]
fn a_link_to_nothing_has_no_preview(cx: &mut TestAppContext) {
    let mut stage = stage(cx, &["one"]);
    std::os::unix::fs::symlink("nowhere", stage.folder.path().join("link")).unwrap();
    stage.until_rows(&["link", "one"]);
    stage.select("link");
    stage.cx.simulate_keystrokes("space");
    assert_eq!(shown(&mut stage), None);
}
