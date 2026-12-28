//! How the person last looked at a page, for whichever window opens it next
//! ([`overterm_layout::Looks`]): the app reads it as it starts and writes it after a
//! change. It is no setting, so it is in no settings' file and none of its words are shown.
//!
//! ```ignore
//! let width: Option<f32> = overterm_window::look("activity", "detail", cx);
//! overterm_window::keep_look("activity", "detail", &width, cx);
//! ```

use std::rc::Rc;

use gpui::{App, Global};
use overterm_layout::Looks;
use serde::Serialize;
use serde::de::DeserializeOwned;

type Writes = Rc<dyn Fn(&Looks, &App)>;

#[derive(Default)]
struct Known {
    looks: Looks,
    /// None: they are gone with the app.
    writes: Option<Writes>,
}

impl Global for Known {}

/// What there was the last time, and who writes it down when it is another.
pub fn set_looks(looks: Looks, writes: impl Fn(&Looks, &App) + 'static, cx: &mut App) {
    cx.set_global(Known { looks, writes: Some(Rc::new(writes)) });
}

/// What `page` kept by this name, if it is something that can be read as that.
pub fn look<T: DeserializeOwned>(page: &str, name: &str, cx: &App) -> Option<T> {
    cx.try_global::<Known>()?.looks.get(page, name)
}

pub fn keep_look(page: &str, name: &str, value: &impl Serialize, cx: &mut App) {
    changes(cx, |looks| looks.keep(page, name, value));
}

/// It is as the page has it by itself again.
pub fn forget_look(page: &str, name: &str, cx: &mut App) {
    changes(cx, |looks| looks.forget(page, name));
}

fn changes(cx: &mut App, change: impl FnOnce(&mut Looks) -> bool) {
    let known = cx.default_global::<Known>();
    if change(&mut known.looks)
        && let Some(writes) = known.writes.clone()
    {
        writes(&cx.global::<Known>().looks, cx);
    }
}
