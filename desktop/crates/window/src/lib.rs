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
//! | `quitting` | the question at the app's end, which can wait until the agents have finished |
//! | `losses` | what a close would take, by whoever knows of it, asked about in one place |
//! | `pane` | what a pane shows, and what the app provides |
//! | `files` | tabs of files that are renamed or deleted |
//! | `panel`, `sidebar` | what a panel or a page says of itself; the rail and the column |
//! | `aside` | the place at the right of the window, one view at a time |
//! | `splits` | a tab's panes side by side, their bars and the lines between them |
//! | `strip`, `tile` | the strip drawn, pressed and dragged; a tab's icon and its marks |
//! | `groups`, `island` | what is done with an island of tabs; one drawn in the strip |
//! | `popover`, `bars` | what is asked under an island's chip or a pinned tab; the bars of focus and broadcast |
//! | `info`, `hover` | what the app tells of a tab, in a panel under it; the card under the pointer |
//! | `checkout` | the checkout that each tab is in, and its branch |
//! | `looks` | how the person left each page, for whichever window opens it next |
//! | `over` | what somebody lays over a pane to ask something |
//! | `suspending` | a tab whose programs are stopped, and what lies over it |
//! | `answering` | the one way by which an agent is answered from outside its pane |
//! | `selecting` | what is done with text that was selected in a terminal: the strip over it, an agent asked about it |
//! | `sheet` | a view of the app's over the whole window, to fill something in |
//! | `asked` | a question of an agent's drawn outside its pane, and how much of it was in sight |
//! | `attending` | what a tab has to tell the person, by all who say something of it |
//! | `wanted` | the tabs of all windows that want the person, and going to one |
//! | `peek` | every tab at once, each as it is now, to go to one |
//! | `asking`, `confirming` | what is asked in the corner; over the window, before what can't be undone |
//! | `slots` | what the app lays into every window: a card under the sidebar's panel, a line under the strip |
//! | `laid` | what is laid over the window to type in and go somewhere from |
//! | `switcher`, `tab_list` | the islands and their tabs to go to; the tabs down a list |
//! | `title_bar` | the window's buttons, its moving and its edges, by system |
//! | `menu`, `menus` | a menu, and those of the strip |
//! | `commands` | what the window does when it is asked: the words of each, its key, whether it can be done now |
//! | `keys` | how the keys are bound, and how one is written |
//! | `rows` | what each feature says of itself for a list of everything, once somebody asks |
//! | `theme` | the colours of all of it, made of the terminal's two |
//! | `card`, `icons` | a card, a button, words over one; the pictures |

mod answering;
mod aside;
mod asked;
mod asking;
mod attending;
mod bars;
mod card;
mod checkout;
mod closing;
pub mod commands;
mod confirming;
mod corner;
mod described;
mod dropping;
mod files;
mod free;
mod groups;
mod hover;
mod icons;
mod info;
mod island;
mod keys;
mod laid;
mod looks;
mod losses;
mod menu;
mod menus;
mod moving;
mod notice;
mod over;
mod pane;
mod panel;
mod peek;
mod place;
mod popover;
mod quitting;
mod rows;
mod selecting;
mod session;
mod sheet;
mod sidebar;
mod slots;
mod splits;
mod strip;
mod suspending;
mod switcher;
mod tab_list;
mod theme;
mod tile;
mod title_bar;
mod wanted;
mod workspace;

#[cfg(test)]
mod tests;

pub use answering::Answered;
pub use asked::{Sight, about, choice, plain};
pub use asking::Question;
pub use attending::Standing;
pub use card::{button, tip};
pub use checkout::{Checkout, TellCheckout};
pub use closing::{ask, window_of, windows};
pub use confirming::Confirmation;
pub use corner::{Corner, CornerId};
pub use files::{OpenFile, save_all};
pub use icons::{Icon, icon};
pub use keys::{
    AskPanel, ShowPanel, bind_keys, has, is_free, key_words, only_shown, words_of_both, written,
};
pub use laid::{over_card, over_field, over_ground, over_keys};
pub use looks::{forget_look, keep_look, look, set_looks};
pub use losses::{
    Asks, Closes, Ends, Going, Losing, Losses, Then, ends_with_the_app, on_stay, would_lose,
};
pub use menu::{Entry, MenuItem};
pub use moving::Takes;
pub use notice::{Notice, Press, notice, set_notice};
/// What a [`Panel`] says of itself in the window read as text.
pub use overterm_e2e::Node;
pub use pane::{Bell, Host, Item, Moment, REVEAL, Runs, Says, Shade, Wishes, Word, WordIs};
pub use panel::{About, BranchNote, Front, Gauge, Panel, PanelCommand, Selected, Stands};
pub use place::{Where, options};
pub use popover::{push, tick};
pub use quitting::{quit, quit_when_done, quits_when_done};
pub use rows::{Row, RowKind, Rows};
pub use session::{LINES, Left, Recalled};
pub use sidebar::panel_header;
pub use slots::{Draw, Place as SlotPlace, Say, Slot, SlotPress, set_slot};
pub use tab_list::{TAB_LIST, TabList};
pub use theme::{Access, ChromeTheme, StatusDotKind, Tone, color, status, status_dot};
pub use wanted::{Agents, Waits, every_tab, go_to_tab, show_info, waits, wanted};
pub use workspace::{Workspace, performs};
