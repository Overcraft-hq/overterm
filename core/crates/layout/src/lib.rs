//! What a window holds, without the window: its tabs in their order, which is
//! selected, the islands some of them stand in, each tab's panes, and what a
//! tab says of itself (its name, its colour, its icon, whether it wants you).
//!
//! Plain values and the rules that change them, each rule one method of
//! [`Tabs`] or [`SplitTree`]: `desktop/crates/window` draws them and turns
//! presses and keys into calls. Nothing here knows what a pane shows, so a
//! rule is tested without a terminal, and where something is drawn is handed
//! in ([`Frames`]) by whoever drew it.

mod activity;
mod aside;
mod closing;
mod color;
mod corner;
mod dragging;
mod dropping;
mod glance;
mod groups;
mod history;
mod hover;
mod ids;
mod list;
mod looks;
mod moving;
mod name;
mod peek;
mod placement;
mod screens;
mod scrollback;
mod session;
mod sidebar;
mod splits;
mod switcher;
mod tabs;
mod tile;

#[cfg(test)]
mod tests;

pub use activity::{Activity, Event, Listening, Mark};
pub use aside::{Aside, Front};
pub use closing::{Closing, GRACE, Recent, close_words, ending_words, grace_words, hidden_words};
pub use color::{Rgb, TabColor, Tint};
pub use corner::corner;
pub use dragging::{Frames, Span};
pub use dropping::Zone;
pub use glance::{
    Does, Figure, Known, Limit, Meter, Presence, Room, Row, Rows, Shows, Wanted, Worry, dock_menu,
    figures, is_same_shape, item_label, item_menu, item_symbol, item_tip, wanted_first,
    wanted_words,
};
pub use groups::{Group, Piece};
pub use history::{History, Place};
pub use hover::{lasting, pane_state};
pub use ids::{GroupId, PaneId, TabId};
pub use list::Section;
pub use looks::Looks;
pub use moving::{Goes, Moving};
pub use name::{PanePlace, PaneTitle, custom_title, shortened};
pub use peek::{Peek, PeekCard};
pub use placement::{Opening, Placement, placement};
pub use screens::{Screen, WindowPlace};
pub use scrollback::{is_blank, trimmed};
pub use session::{
    FilePlace, Moment, SavedAgent, SavedGroup, SavedPane, SavedPanes, SavedPin, SavedTab, Session,
};
pub use sidebar::{NARROWEST, Sidebar};
pub use splits::{Axis, Direction, Divider, Focus, Rect, SplitTree};
pub use switcher::found;
pub use tabs::{Tab, Tabs};
pub use tile::{Agent, Glyph, Kind, Program, Symbol, Tile};
