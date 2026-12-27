//! What the system tells the person of a tab that needs him while he looks
//! elsewhere, with no window of ours: which notice is shown, what it says, what can
//! be pressed on it, and when it is taken back.
//!
//! [`Notices`] decides all of it and does none of it: it is told what is news
//! ([`News`]) and where the tab is ([`Place`]), and gives [`Order`]s. A press comes
//! back to it ([`Notices::pressed`]) and leaves it as what is to be done
//! ([`Pressed`]).
//!
//! ```
//! use overterm_agents::attention::{Attention, Source, Mark};
//! use overterm_layout::TabId;
//! use overterm_notify::{News, Notices, Order, Place, Settings};
//!
//! # let now = std::time::Instant::now();
//! let (tab, settings) = (TabId::new(), Settings::read(|_| None));
//! let mut notices = Notices::new("what only this run is called");
//! let mut attention = Attention::default();
//! let checks = (Source::Checks, Mark::Failed, "2 checks failed");
//! if attention.tell(checks.0, checks.1, checks.2, false, now) {
//!     let news = News::told((tab, "web"), &attention, checks);
//!     let orders = notices.tell(&news, Place::default(), &settings);
//!     assert!(matches!(&orders[..], [Order::Show(it)] if it.body == "2 checks failed"));
//! }
//! // They are green again.
//! attention.over(Source::Checks);
//! assert!(matches!(&notices.over(tab, Source::Checks)[..], [Order::TakeBack(_)]));
//! ```
//!
//! What a notice says can be read on a locked screen, and stays where the system
//! lists them. So every word of it has gone through [`shown`], and a setting leaves
//! the words out altogether ([`Settings::says_what`]).
//!
//! An agent's no is a button where it can be nothing else. Its yes is one only where
//! nobody has to guess what he allows: all that it asks about is in the notice, as it
//! is on the screen, and that yes goes no further than this once. Which one was
//! pressed is all that is handed on. What is typed then, and whether the agent still
//! asks the same, [`Question::answer`] says on the screen as it is by then.
//!
//! [`shown`]: overterm_agents::shown
//! [`Question::answer`]: overterm_agents::question::Question::answer

mod about;
mod badge;
#[cfg(any(target_os = "linux", all(test, unix)))]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
mod notice;
mod notices;
mod settings;
mod system;
#[cfg(any(windows, test))]
mod toasts;
mod words;

#[cfg(test)]
mod tests;

pub use about::{About, Place};
pub use badge::Badge;
pub use notice::{Button, InWindow, Notice, NoticeId, Order, Press, Pressed};
pub use notices::Notices;
pub use settings::{SAYS_WHAT, Settings, Sound};
pub use system::{Desktop, Heard, Identity, Unable, desktop, nobody};
pub use words::{News, Page};
