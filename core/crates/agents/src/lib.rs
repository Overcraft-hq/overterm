//! The coding agents that run in the panes, with no interface: no process is
//! started here and no file is read. Whoever has a pane's text, a hook's words
//! or a session's log hands it in.
//!
//! - [`screen::Screen`]: what a pane shows, and whether an agent [asks]
//!   something on it: [`question::Question`], with the choices it gives.
//!   [`answer`]: which key takes one, and when words may be typed.
//! - [`attention::Attention`]: what a tab has to tell the person, whose word that
//!   is, and when it is over.
//! - [`inbox::Inbox`]: all that waits for the person, what can be done of each there,
//!   and in which order.
//! - [`card::Card`]: a tab as the list of all agents shows it, and which comes
//!   first. [`logs`]: whose log is whose.
//! - [`conversations`]: those that can be picked up again in a checkout, found by their
//!   words, and which of them a tab has.
//! - [`brief::Brief`]: what a person hands an agent to look at, and the mask before it.
//! - [`finder`]: whether an agent's program is where a shell finds it.
//! - [`hooks`]: what Claude Code says of itself while it runs.
//! - [`queue::Queue`]: the prompts that wait for a pane's agent.
//! - [`told`]: what an agent tells the person and the other agents by itself.
//!   [`hand_back`]: what it asks the person to do himself.
//! - [`quit`]: quitting once the agents have finished.
//! - [`watch`]: the agents that say nothing, which are read and which have gone quiet.
//! - [`start::Start`]: how an agent is started, and which conversation it goes on
//!   with; [`denials`], the commands that it is refused, and the [`guards`] that say
//!   which. [`isolation`]: the sandbox that holds its commands, and what is said where
//!   there is none.
//!
//! What an agent shows somebody else may have written: a page that it read, a
//! file's name, a command with a password in it. What leaves this crate to be
//! drawn has gone through [`shown`].
//!
//! [asks]: screen::Screen::asks

pub mod answer;
pub mod attention;
pub mod brief;
pub mod card;
pub mod conversations;
pub mod denials;
pub mod finder;
pub mod guards;
pub mod hand_back;
pub mod hooks;
pub mod inbox;
pub mod isolation;
pub mod logs;
pub mod question;
pub mod queue;
pub mod quit;
pub mod screen;
pub mod shown;
pub mod start;
pub mod table;
pub mod told;
pub mod watch;
