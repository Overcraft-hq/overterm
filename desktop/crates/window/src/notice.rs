//! A word of the app's own at the strip's end, one at a time: that a newer
//! version is there (docs/rust.md, Updates). The app sets it for every window;
//! a press does what the app said.

use std::rc::Rc;

use gpui::{App, Global, SharedString, Window};

/// What a press on it does.
pub type Press = Rc<dyn Fn(&mut Window, &mut App)>;

/// What the chip says, and what a press does.
#[derive(Clone)]
pub struct Notice {
    pub id: &'static str,
    pub words: SharedString,
    /// All of it, under the pointer and to who can't see it.
    pub says: SharedString,
    pub press: Press,
    /// Its ×, where it can be put away.
    pub dismiss: Option<Press>,
}

#[derive(Default)]
struct Shown(Option<Notice>);

impl Global for Shown {}

/// The chip in every window's strip from now on, or none.
pub fn set_notice(notice: Option<Notice>, cx: &mut App) {
    let same = |it: &Notice, other: &Notice| it.id == other.id && it.words == other.words;
    let before = cx.try_global::<Shown>().and_then(|it| it.0.as_ref());
    let is_same = match (before, &notice) {
        (None, None) => true,
        (Some(it), Some(other)) => same(it, other) && it.says == other.says,
        _ => false,
    };
    if is_same {
        return;
    }
    cx.set_global(Shown(notice));
    cx.refresh_windows();
}

/// What the strip shows.
pub fn notice(cx: &App) -> Option<&Notice> {
    cx.try_global::<Shown>()?.0.as_ref()
}
