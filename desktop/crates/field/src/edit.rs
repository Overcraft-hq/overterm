//! What is asked of whatever has the keyboard, a file, a terminal or a line of
//! text: by the Edit menu, which knows of none of them. Each answers what it can
//! do now and only that, which is how the menu knows what to grey.

use gpui::{Action, InteractiveElement, actions};

actions!(edit, [Undo, Redo, Cut, Copy, Paste, SelectAll, Find, Save]);

/// What every menu calls them.
pub mod words {
    pub const UNDO: &str = "Undo";
    pub const REDO: &str = "Redo";
    pub const CUT: &str = "Cut";
    pub const COPY: &str = "Copy";
    pub const PASTE: &str = "Paste";
    pub const SELECT_ALL: &str = "Select All";
    pub const FIND: &str = "Find…";
    pub const SAVE: &str = "Save";
}

/// The names that a field of another make has for the first six, each while it
/// can be done.
pub type Names = [Option<Box<dyn Action>>; 6];

/// For what is around such a field: does by that name what is asked by ours.
pub fn known_as<E: InteractiveElement>(mut around: E, names: Names) -> E {
    let ours: [&dyn Action; 6] = [&Undo, &Redo, &Cut, &Copy, &Paste, &SelectAll];
    for (ours, name) in ours.into_iter().zip(names) {
        let Some(name) = name else { continue };
        around = around.on_boxed_action(ours, move |_, window, cx| {
            window.dispatch_action(name.boxed_clone(), cx);
        });
    }
    around
}
