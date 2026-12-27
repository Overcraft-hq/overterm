//! The app's window: a strip of tabs in the title bar, and below it, on a
//! ground of its own, the cards of what is in front.
//!
//! [`Workspace`] is the view at a window's root. What it can't do itself, a
//! terminal made with the app's shells or a file opened in its editor, it has
//! from its [`Host`]. The rules, which tab goes where, are `overterm-layout`'s.
//!
//! | Module | What |
//! |---|---|
//! | `workspace` | the window's tabs and panes, what their programs say, what a key asks |
//! | `session` | a window as it is kept for the next time, and opened from that |
//! | `closing` | the questions at closing, the half minute after it, a tab opened again |
//! | `pane` | what a pane shows, and what the app provides |
//! | `files` | tabs of files that are renamed or deleted |
//! | `panel`, `sidebar` | what a panel or a page says of itself; the rail and the column |
//! | `splits` | a tab's panes side by side, their bars and the lines between them |
//! | `strip`, `tile` | the strip drawn, pressed and dragged; a tab's icon and its marks |
//! | `groups`, `island` | what is done with an island of tabs; one drawn in the strip |
//! | `popover`, `bars` | what is asked under an island's chip or a pinned tab; the bars of focus and broadcast |
//! | `checkout` | the branch the tab in front is on |
//! | `switcher`, `tab_list` | the islands and their tabs to go to; the tabs down a list |
//! | `title_bar` | the window's buttons, its moving and its edges, by system |
//! | `menu`, `menus` | a menu, and those of the strip |
//! | `keys` | the window's own keys, and how a key is written |
//! | `theme` | the colours of all of it, made of the terminal's two |
//! | `card`, `icons` | a card, a button, words over one; the pictures |

mod bars;
mod card;
mod checkout;
mod closing;
mod files;
mod groups;
mod icons;
mod island;
mod keys;
mod menu;
mod menus;
mod pane;
mod panel;
mod popover;
mod session;
mod sidebar;
mod splits;
mod strip;
mod switcher;
mod tab_list;
mod theme;
mod tile;
mod title_bar;
mod workspace;

#[cfg(test)]
mod tests;

pub use card::{button, tip};
pub use checkout::{Checkout, TellCheckout};
pub use closing::{quit, windows};
pub use files::OpenFile;
pub use icons::{Icon, icon};
pub use keys::{
    Broadcast, FocusFront, FocusGroup, FocusSidebar, GoBack, GoForward, GoToGroup, GroupTabs,
    NextAttention, NextColumn, PreviousColumn, ReopenTab, ShowPanel, StashGroup, SwitchGroup,
    ToggleSidebar, bind_keys,
};
pub use menu::{Entry, MenuItem};
pub use pane::{Host, Item, REVEAL, Runs};
pub use panel::{About, Front, Panel, Stands};
pub use session::{LINES, Recalled};
pub use sidebar::panel_header;
pub use tab_list::{TAB_LIST, TabList};
pub use theme::{ChromeTheme, Tone};
pub use title_bar::options;
pub use workspace::{Workspace, performs};
