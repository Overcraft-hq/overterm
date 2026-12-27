//! Which island a new tab joins: the one rule, so that every way of opening a
//! tab answers it alike.
//!
//! Chrome's is "the island of the tab it opens from", and that is wrong here.
//! An island is usually a checkout, so it ends up with every tab there is;
//! from then on every new one fell into it unasked, and a drag was the only
//! way out. So a tab joins only where that is unmistakably meant: the
//! island's own `+`, the folder someone bound to it, the island the strip is
//! narrowed to, or one that was asked and said yes.

use crate::ids::GroupId;

/// What was asked for. An island's folder answers one of these, not the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opening {
    /// Another tab where you are: New Tab, the strip's `+`.
    Here,
    /// A folder: from the sidebar, a file manager, the command line. This is
    /// the one that "tabs opened in this folder join" is about.
    Folder,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placement {
    /// Outside every island.
    Loose,
    Join(GroupId),
    /// Nothing says that it belongs in the island and nothing says that it
    /// doesn't: the island is the whole strip, so there is no outside to read
    /// it from. The tab opens loose and the window offers to move it, once;
    /// the answer is the island's.
    Ask(GroupId),
}

/// - `anchor`: the island of the tab the new one is opened from.
/// - `focused`: the island the strip is narrowed to.
/// - `bound`: the island whose folder the new tab's is under, when someone
///   ticked that.
/// - `takes_new_tabs`: what the anchor's island answered, if it was asked.
/// - `has_tab_outside`: some tab in the strip isn't in the anchor's island.
pub fn placement(
    opening: Opening,
    anchor: Option<GroupId>,
    focused: Option<GroupId>,
    bound: Option<GroupId>,
    takes_new_tabs: Option<bool>,
    has_tab_outside: bool,
) -> Placement {
    // The strip shows that island and nothing else: a loose tab would open
    // out of sight.
    if let Some(focused) = focused {
        return Placement::Join(focused);
    }
    // A ticked folder is the most anybody has said about where a tab belongs,
    // unless that very island was told since to take no new ones. Only for an
    // opening that names a folder: New Tab's is inherited, and inside a bound
    // island it is always the island's own.
    if let (Opening::Folder, Some(bound)) = (opening, bound)
        && !(Some(bound) == anchor && takes_new_tabs == Some(false))
    {
        return Placement::Join(bound);
    }
    let Some(anchor) = anchor else { return Placement::Loose };
    match takes_new_tabs {
        Some(true) => Placement::Join(anchor),
        Some(false) => Placement::Loose,
        None if has_tab_outside => Placement::Loose,
        None => Placement::Ask(anchor),
    }
}
