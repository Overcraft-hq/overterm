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
//! | `hands` | what a process is changed with, one for the app |
//! | `holding` | what was stopped or kept from here, and what the closed panes left; its file |
//! | `earlier` | what an earlier run left or stopped: asked about once, as the app starts |
//! | `left` | what an agent that ended left running: said on its tab |
//! | `links` | from another view to a tab, a process or a port here |
//! | `switcher` | the ports and the busiest processes over any tab, to go to one |
//! | `keys` | every key of its own, what each does, and why it can't |
//! | `rows` | the lists: their columns, a row, a cell |
//! | `closer`, `detail` | the chosen row: what is made of it, with its charts, and how it is drawn |
//! | `side` | the sections, the busiest, the computer's figures |
//! | `head` | over the list and under it: the filter, how it is arranged, what is to be said |

mod closer;
mod detail;
mod doing;
mod earlier;
mod hands;
mod head;
mod holding;
mod keys;
mod left;
mod links;
mod making;
mod page;
mod panel;
mod quitting;
mod reads;
mod remembering;
mod rows;
mod side;
mod switcher;
#[cfg(test)]
mod tests;
mod verbs;

pub use hands::Hands;
pub use holding::Holding;
pub use left::{LeftRunning, Minds};
pub use links::{Link, show};
pub use page::Wishes;
pub use panel::{ACTIVITY, Activity};
pub use reads::Reads;
