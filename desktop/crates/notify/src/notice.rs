//! A notice: what it says, what can be pressed on it, and what became of a press.

use std::fmt;

use crate::about::About;
use crate::settings::Sound;

/// Which notice, among all that this run and any before it showed: a system keeps
/// what a run left that crashed, and somebody may press it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct NoticeId {
    run: String,
    number: u64,
}

impl NoticeId {
    pub(crate) fn new(run: &str, number: u64) -> Self {
        Self { run: run.to_owned(), number }
    }

    /// From what [`Display`](fmt::Display) made of it.
    pub fn parse(text: &str) -> Option<Self> {
        let (run, number) = text.rsplit_once('/')?;
        Some(Self::new(run, number.parse().ok()?))
    }

    /// Its number, if `run` showed it.
    pub(crate) fn of(&self, run: &str) -> Option<u64> {
        (self.run == run).then_some(self.number)
    }
}

impl fmt::Display for NoticeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.run, self.number)
    }
}

/// What the person does with a notice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Press {
    /// The notice itself, or its Open.
    Open,
    /// The agent's choice of this number.
    Choice(u8),
    /// Words for the agent.
    Reply(String),
    /// Put away.
    Dismiss,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Button {
    /// [`Press::Open`] or a [`Press::Choice`].
    pub press: Press,
    pub title: String,
    /// It says no, and is drawn so where a system can.
    pub is_no: bool,
}

impl Button {
    pub(crate) fn open() -> Self {
        Self { press: Press::Open, title: "Open".into(), is_no: false }
    }
}

/// A notice as the system is to show it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub id: NoticeId,
    /// The next one with this name takes its place.
    pub tag: String,
    pub title: String,
    /// Whose it is, where it isn't Overterm's: the site of a page.
    pub from: Option<String>,
    /// Plain text, of several lines. Where a system reads markup in it, whoever
    /// hands it over writes its signs as signs.
    pub body: String,
    /// The agent's choices, and Open after them.
    pub buttons: Vec<Button>,
    /// Words can be sent to the agent: what the empty field says.
    pub reply: Option<String>,
    pub sound: Sound,
    /// Shown though Overterm is in front by now: no tab there says it.
    pub is_for_all: bool,
}

/// What the window says itself, in its corner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InWindow {
    pub about: About,
    pub title: String,
    pub body: String,
}

/// What is to be done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Order {
    Show(Box<Notice>),
    InWindow(InWindow),
    /// The notices with these tags go, wherever a system still has them.
    TakeBack(Vec<String>),
}

/// What a press comes to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pressed {
    /// What the notice was about. `None` where nobody knows any more: the app comes
    /// to the front, and that is all.
    pub about: Option<About>,
    /// Which one it was. Who keeps the question that an agent asked keeps it by
    /// this.
    pub notice: NoticeId,
    pub press: Press,
    /// He answered, and nobody gets that answer: the notice didn't stand any more. He
    /// has to be told so.
    pub is_late: bool,
}
