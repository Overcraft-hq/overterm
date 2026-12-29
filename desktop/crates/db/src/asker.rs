//! Where a view of the page asks its questions: its window's confirmation,
//! over the window, outside of what is being done now.

use gpui::{AnyWindowHandle, App, Context, WeakEntity, Window};
use overterm_window::{Confirmation, Workspace};

/// A view's window, to ask in.
#[derive(Clone)]
pub struct Asker {
    pub workspace: WeakEntity<Workspace>,
    pub handle: AnyWindowHandle,
}

impl Asker {
    /// `confirmation` asked; a yes does `then` on the view that asked.
    pub fn ask<V: 'static>(
        &self,
        confirmation: Confirmation,
        then: impl FnOnce(&mut V, &mut Context<V>) + 'static,
        cx: &mut Context<V>,
    ) {
        let view = cx.weak_entity();
        let answered = move |yes: bool, _: &mut Window, cx: &mut App| {
            if yes {
                let _ = view.update(cx, |it, cx| then(it, cx));
            }
        };
        let Asker { workspace, handle } = self.clone();
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, cx| {
                let _ =
                    workspace.update(cx, |it, cx| it.confirm(confirmation, answered, window, cx));
            });
        });
    }
}
