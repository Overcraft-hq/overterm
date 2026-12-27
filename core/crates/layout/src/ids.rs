//! Names for what a window holds: handed out once in a process, so that one
//! moved to another window keeps its own. Never written down — a session
//! names a tab by its place.

use std::sync::atomic::{AtomicU64, Ordering};

macro_rules! ids {
    ($($(#[$doc:meta])* $name:ident),*) => {$(
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(u64);

        impl $name {
            #[allow(clippy::new_without_default)]
            pub fn new() -> Self {
                static NEXT: AtomicU64 = AtomicU64::new(1);
                Self(NEXT.fetch_add(1, Ordering::Relaxed))
            }

            /// For what needs a number, such as an element's name.
            pub fn number(self) -> u64 {
                self.0
            }
        }
    )*};
}

ids!(
    /// A tab.
    TabId,
    /// An island of tabs.
    GroupId,
    /// One of a tab's panes.
    PaneId
);
