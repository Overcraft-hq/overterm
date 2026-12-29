//! The panel's part of a preview, with a system that puts nothing on the screen.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use futures::channel::mpsc::UnboundedSender;
use gpui::{TestAppContext, Window};
use overterm_quick_look::Arrow;

use super::stage::{Stage, stage};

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
    Some(path.strip_prefix(stage.top()).unwrap().to_str().unwrap().to_owned())
}

#[gpui::test]
fn space_shows_the_selected_note(cx: &mut TestAppContext) {
    let mut stage = stage(cx, &[("Plan.md", ""), ("Work/Idea.md", "")]);
    stage.panel(|it, window, cx| {
        it.selected = Some("Work".into());
        window.focus(&it.focus, cx);
    });
    stage.cx.run_until_parked();
    assert_eq!(shown(&mut stage), None);
    stage.cx.simulate_keystrokes("space");
    assert_eq!(shown(&mut stage).as_deref(), Some("Work"));
    // The keys pressed in the preview, then in the list with the preview beside it.
    for (arrow, wanted) in [
        (Arrow::Down, "Plan.md"),
        (Arrow::Up, "Work"),
        (Arrow::Right, "Work"),
        (Arrow::Right, "Work/Idea.md"),
        (Arrow::Left, "Work"),
    ] {
        SHOWN.with_borrow(|it| it.as_ref().unwrap().1.unbounded_send(arrow).unwrap());
        assert_eq!(shown(&mut stage).as_deref(), Some(wanted), "{arrow:?}");
    }
    stage.cx.simulate_keystrokes("end");
    assert_eq!(shown(&mut stage).as_deref(), Some("Plan.md"));
    stage.cx.simulate_keystrokes("space");
    assert_eq!(shown(&mut stage), None);
    // It goes with the list.
    stage.cx.simulate_keystrokes("space");
    assert!(shown(&mut stage).is_some());
    stage.window(|it, window, cx| it.toggle_sidebar(window, cx));
    assert_eq!(shown(&mut stage), None);
}
