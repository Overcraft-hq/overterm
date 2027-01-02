//! Whether a tab is busy and what it has to tell you: the marks in the strip
//! all come from this.

use std::time::{Duration, Instant};

/// Something a terminal said that can matter to someone not looking.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Bell,
    Notification {
        title: String,
        body: String,
    },
    /// At work; how far along, 0 to 100, when the program said.
    Working(Option<u8>),
    /// No longer at work.
    Stopped,
    /// It said that it finished, or that it failed.
    Finished,
    Failed,
    /// A command ended, by the shell's word.
    CommandEnded {
        exit_code: Option<i32>,
        ran: Duration,
    },
}

impl Event {
    /// Whether an agent that says this has ended its turn: it stopped working, or it waits
    /// for the person. `was_working`: before it said so.
    pub fn ends_a_turn(&self, was_working: bool) -> bool {
        match self {
            Self::Stopped | Self::Failed => was_working,
            Self::Finished | Self::Notification { .. } => true,
            Self::Bell | Self::Working(_) | Self::CommandEnded { .. } => false,
        }
    }
}

/// What a tab has to tell you, by urgency: it shows the most urgent since you
/// last looked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Mark {
    #[default]
    None,
    /// Finished while you weren't looking.
    Done,
    Failed,
    /// Wants you: a bell, or a program that said so.
    Waiting,
}

/// How an event is taken.
#[derive(Clone, Copy, Debug)]
pub struct Listening {
    /// The tab is selected in the window in front: nothing needs marking, you
    /// saw it happen.
    pub visible: bool,
    /// How long a command must have run for its end to be news.
    pub long_command: Duration,
    /// Whether a bell marks the tab.
    pub bell_marks: bool,
}

impl Listening {
    pub const LONG_COMMAND: Duration = Duration::from_secs(10);

    pub fn new(visible: bool) -> Self {
        Self { visible, long_command: Self::LONG_COMMAND, bell_marks: true }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Told {
    mark: Mark,
    /// What to say about it, when there is something specific.
    note: Option<String>,
    /// Since when it waits for you.
    waiting_since: Option<Instant>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Activity {
    /// Since when it is at work.
    working: Option<Instant>,
    percent: Option<u8>,
    told: Told,
    /// A failure that you haven't seen, under the question that is more urgent: once that
    /// is answered the mark is the failure's.
    beneath: Option<Told>,
    /// What you last looked at, until something new happens: what Mark as
    /// Unread puts back.
    seen: Option<Told>,
}

impl Activity {
    /// As it is shown, where more than its terminal has a word in it.
    pub fn shown(
        mark: Mark,
        note: Option<&str>,
        waiting_since: Option<Instant>,
        working: Option<(Instant, Option<u8>)>,
    ) -> Self {
        let told = Told { mark, note: note.map(str::to_owned), waiting_since };
        let (working, percent) = working.unzip();
        Self { working, percent: percent.flatten(), told, beneath: None, seen: None }
    }

    pub fn is_working(&self) -> bool {
        self.working.is_some()
    }

    pub fn working_since(&self) -> Option<Instant> {
        self.working
    }

    /// How far along, 0 to 100; None when it isn't working or didn't say.
    pub fn percent(&self) -> Option<u8> {
        self.percent
    }

    pub fn mark(&self) -> Mark {
        self.told.mark
    }

    pub fn note(&self) -> Option<&str> {
        self.told.note.as_deref()
    }

    /// What it asks, on one line, while it waits and said something: shown in
    /// place of its name. An agent's name in front is left out, since the
    /// tab's icon says that.
    pub fn question(&self) -> Option<String> {
        self.asked(120)
    }

    /// The same, of so many characters at `most`.
    pub fn asked(&self, most: usize) -> Option<String> {
        let note = self.note().filter(|_| self.told.mark == Mark::Waiting)?;
        let line = note.split_whitespace().collect::<Vec<_>>().join(" ");
        let mut asked = line.as_str();
        for name in ["Claude Code", "Claude", "Codex", "opencode", "pi", "Gemini CLI", "Gemini"] {
            let sent = asked.strip_prefix(name).and_then(|it| it.strip_prefix(" — "));
            if let Some(rest) = sent.filter(|it| !it.is_empty()) {
                asked = rest;
                break;
            }
        }
        let is_named = asked.len() < line.len();
        let mut chars = asked.chars();
        let first = chars.next()?;
        let first = if is_named { first.to_uppercase().to_string() } else { first.into() };
        let line = first + chars.as_str();
        Some(match line.char_indices().nth(most) {
            Some(_) => line.chars().take(most - 1).chain(['…']).collect(),
            None => line,
        })
    }

    pub fn waiting_since(&self) -> Option<Instant> {
        self.told.waiting_since
    }

    pub fn needs_attention(&self) -> bool {
        self.told.mark != Mark::None
    }

    /// Whether its mark just went up: the moment to tell someone. Whether it
    /// works is followed either way.
    pub fn handle(&mut self, event: Event, how: Listening, now: Instant) -> bool {
        let (mark, note) = match event {
            Event::Bell if !how.bell_marks => return false,
            Event::Bell => (Mark::Waiting, None),
            Event::Notification { title, body } => {
                let said = [title, body].into_iter().filter(|it| !it.is_empty());
                (Mark::Waiting, Some(said.collect::<Vec<_>>().join(" — ")))
            }
            Event::Working(percent) => {
                self.seen = None;
                self.working.get_or_insert(now);
                self.percent = percent.map(|it| it.min(100));
                // It moved on: what it asked was answered.
                if self.told.mark == Mark::Waiting {
                    self.told = self.beneath.take().unwrap_or_default();
                }
                return false;
            }
            Event::Stopped if !self.stop() => return false,
            Event::Stopped => (Mark::Done, Some("Finished".into())),
            Event::Finished => {
                self.stop();
                (Mark::Done, Some("Finished".into()))
            }
            Event::Failed => {
                self.stop();
                (Mark::Failed, Some("Failed".into()))
            }
            Event::CommandEnded { exit_code, ran } => {
                self.seen = None;
                match exit_code {
                    _ if ran < how.long_command => return false,
                    None | Some(0) => (Mark::Done, Some("Command finished".into())),
                    Some(code) => (Mark::Failed, Some(format!("Command failed (exit {code})"))),
                }
            }
        };
        if how.visible {
            return false;
        }
        let waiting_since = (mark == Mark::Waiting).then_some(now);
        let told = Told { mark, note, waiting_since };
        if mark <= self.told.mark {
            // It failed while the question waits.
            if (mark, self.told.mark) == (Mark::Failed, Mark::Waiting) {
                self.beneath = Some(told);
            }
            return false;
        }
        let before = std::mem::replace(&mut self.told, told);
        if before.mark == Mark::Failed {
            self.beneath = Some(before);
        }
        true
    }

    fn stop(&mut self) -> bool {
        self.percent = None;
        self.working.take().is_some()
    }

    /// You looked at the tab. A second look forgets nothing.
    pub fn seen(&mut self) {
        if self.needs_attention() {
            self.beneath = None;
            self.seen = Some(std::mem::take(&mut self.told));
        }
    }

    /// Mark as Unread: what you last looked at is back, with its words and
    /// since when; a plain mark when there was none, or the tab has moved on.
    pub fn mark_unread(&mut self) {
        if !self.needs_attention() {
            self.told = self.seen.take().unwrap_or_else(|| Told {
                mark: Mark::Done,
                note: Some("Marked as unread".into()),
                waiting_since: None,
            });
        }
    }

    /// Its state in words, for who can't see a dot or tell its colour.
    pub fn words(&self) -> &'static str {
        match self.told.mark {
            Mark::Waiting => "Waiting for you",
            Mark::Failed => "Failed",
            Mark::Done => "Finished",
            Mark::None if self.is_working() => "Working",
            Mark::None => "Idle",
        }
    }
}
