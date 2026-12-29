//! Activity: what runs on the computer, whose it is and what it uses, as a page
//! over the window's tabs. What is so is `overterm-activity`'s; here it is shown.
//!
//! | Module | What |
//! |---|---|
//! | `panel` | the page as a window has it |
//! | `page` | what it shows and what the person made of it; when it reads |
//! | `reads` | what the computer is read with, one for the app |
//! | `making` | a reading made into rows, away from the interface |
//! | `verbs` | what can be done to a process, for its menu, its detail and the keys |
//! | `doing` | a verb from the key to its end: asked, read again, sent, watched |
//! | `asking` | what an agent is told of a process or of the list |
//! | `leading` | from a process to its program, its folder, its tab, a tool of the system's; the list as a file |
//! | `hands` | what a process is changed with, one for the app |
//! | `holding` | what was stopped or kept from here, and what the closed panes left; its file |
//! | `earlier` | what an earlier run left or stopped: asked about once, as the app starts |
//! | `left` | what an agent that ended left running: said on its tab |
//! | `watching` | "tell me when" a process ends or a port listens or is free: looked after, and said |
//! | `saying` | something said on a tab |
//! | `links` | from another view to a tab, a process or a port here |
//! | `listening` | the ports for a list of everything |
//! | `pills` | the ports of the panes in front, for their bars, and what is done about one there |
//! | `switcher` | the ports and the busiest processes over any tab, to go to one |
//! | `keys` | every key of its own, what each does, and why it can't |
//! | `rows` | the lists: their columns, a row, a cell |
//! | `closer`, `detail` | the chosen row: what is made of it, with its charts, and how it is drawn |
//! | `ended` | what ran in the tabs and ended a moment ago, under the processes |
//! | `filters` | the filters with a name, and their file |
//! | `typed` | one line that is typed over the window: a name, a port |
//! | `side` | the sections, the busiest, the computer's figures |
//! | `head` | over the list and under it: the filter, how it is arranged, what is to be said |

mod asking;
mod closer;
mod detail;
mod doing;
mod earlier;
mod ended;
mod filters;
mod hands;
mod head;
mod holding;
mod keys;
mod leading;
mod leaving;
mod left;
mod links;
mod listening;
mod making;
mod page;
mod panel;
mod pills;
mod quitting;
mod reads;
mod remembering;
mod rows;
mod saying;
mod side;
mod switcher;
#[cfg(test)]
mod tests;
mod typed;
mod verbs;
mod watching;

pub use hands::{Hands, Room};
pub use holding::Holding;
pub use left::Minds;
pub use links::{Link, show};
pub use page::Wishes;
pub use panel::{ACTIVITY, Activity};
pub use pills::{free, stop};
pub use reads::Reads;
pub use saying::Said;
