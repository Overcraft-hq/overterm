//! What a tab has to tell the person: when it needs him, whose word that is, and
//! when it is over.
//!
//! What its terminal says is [`Activity`]'s. Others say something of a tab too: an
//! agent's hooks, a question on its screen, a write that waits to be allowed, a
//! cluster, a full disk. Each has a word of its own here for as long as it holds,
//! and the most urgent is the tab's mark. When that is answered, what it stood in
//! front of is there again: nobody has seen it yet.

use std::cmp::Reverse;
use std::time::{Duration, Instant};

pub use overterm_layout::{Activity, Event, Listening, Mark};

use crate::question::Asks;
use crate::shown;

/// Who says it, the first before the next where two are as urgent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Source {
    /// A write that Terraform waits to be allowed, in any pane of the tab.
    Terraform,
    /// A write that an agent asked Overterm's own tools for.
    Tool,
    /// A program that wants the clipboard.
    Clipboard,
    /// The agent's hooks: what it asks to run.
    Hook,
    /// A question that was read off the screen.
    Screen,
    /// What was spent, over what the person allowed.
    Budget,
    Disk,
    /// What the checkout deploys.
    Cluster,
    /// The checks of the branch's pull request.
    Checks,
    Container,
    /// A page in the tab's browser.
    Page,
    /// A plan, an apply, a rollout that somebody followed, a watch: it is done.
    Run,
    /// What an agent that ended left running.
    LeftBehind,
}

impl Source {
    /// Said to who looks at the tab too: it isn't in the terminal, or it is said
    /// over whatever the person does there.
    fn is_for_all(self) -> bool {
        matches!(
            self,
            Self::Terraform | Self::Tool | Self::Clipboard | Self::Budget | Self::LeftBehind
        )
    }

    /// Something that is so until it is over, and may be said again all the while.
    fn stands(self) -> bool {
        !matches!(self, Self::Budget | Self::Container | Self::Page | Self::Run | Self::LeftBehind)
    }

    /// In the terminal, where who looks at the tab sees it.
    fn is_on_screen(self) -> bool {
        matches!(self, Self::Hook | Self::Screen)
    }

    /// Other words for the same trouble, or better ones: nobody is told twice.
    fn is_quiet(self) -> bool {
        matches!(self, Self::Hook | Self::Page | Self::Disk)
    }

    /// Nobody is there to see it in the end, so it is told under a mark too that
    /// is more urgent.
    fn is_told_beneath(self) -> bool {
        self == Self::Cluster
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Word {
    from: Source,
    mark: Mark,
    words: String,
    since: Instant,
    /// Of two that are as urgent, and from one of those who are told as they come.
    order: u64,
}

/// One tab's.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Attention {
    terminal: Activity,
    /// Since when it works.
    working: Option<Instant>,
    /// One of each at most.
    words: Vec<Word>,
    /// What was there when the person last looked, for Mark as Unread; until the
    /// tab goes on.
    seen: Option<(Activity, Vec<Word>)>,
    /// What still stands and he has seen. It is no news again, and no mark.
    known: Vec<Word>,
    order: u64,
}

impl Attention {
    /// Its terminal said something. Whether its mark just went up: the moment to
    /// tell somebody.
    pub fn hear(&mut self, event: Event, how: Listening, now: Instant) -> bool {
        let before = self.mark();
        match event {
            Event::Working(_) => {
                self.seen = None;
                // The agent went on, so what it asked was answered: its hooks say
                // nothing of that until the tool is done. What waits for a word
                // elsewhere waits all the same: an agent that called a tool works
                // until the tool has answered.
                self.words.retain(|it| it.from != Source::Hook);
            }
            Event::CommandEnded { .. } => self.seen = None,
            _ => {}
        }
        let event = match event {
            // Codex says the whole command that it asks for.
            Event::Notification { title, body } => {
                Event::Notification { title: shown::line(&title), body: shown::line(&body) }
            }
            event => event,
        };
        let is_raised = self.terminal.handle(event, how, now);
        self.working = self.working.or(Some(now)).filter(|_| self.terminal.is_working());
        is_raised && self.mark() > before
    }

    /// `from` says that the tab failed, is done or waits. `is_visible`: it is in
    /// front of the person. Whether that is news to him.
    pub fn tell(
        &mut self,
        from: Source,
        mark: Mark,
        words: &str,
        is_visible: bool,
        now: Instant,
    ) -> bool {
        if self.known.iter().any(|it| it.from == from && it.words == words) {
            return false;
        }
        let word = |since, order| Word { from, mark, words: words.to_owned(), since, order };
        if is_visible && !from.is_for_all() {
            // The Inbox has it all the same.
            if from.stands() && !from.is_on_screen() {
                self.known.retain(|it| it.from != from);
                self.known.push(word(now, 0));
            }
            return false;
        }
        let shown = self.mark();
        let at = self.words.iter().position(|it| it.from == from);
        if at.is_some_and(|at| self.words[at].mark > mark || self.words[at].words == words) {
            return false;
        }
        let before = at.map(|at| self.words.remove(at)).filter(|it| it.mark == mark);
        self.known.retain(|it| it.from != from);
        self.order += 1;
        // It waits since it began to, whatever it says of that now.
        self.words.push(word(before.as_ref().map_or(now, |it| it.since), self.order));
        let is_told = mark >= shown || from.is_told_beneath();
        !is_visible && is_told && !(before.is_some() && from.is_quiet())
    }

    /// What an agent that gives no sign itself shows on its screen, read while
    /// nobody looks. As [`Attention::tell`], and [`Attention::over`] when it asks
    /// nothing any more.
    pub fn read(&mut self, asks: &Asks, is_visible: bool, now: Instant) -> bool {
        match asks.says() {
            Some(words) => self.tell(Source::Screen, Mark::Waiting, words, is_visible, now),
            None => {
                self.over(Source::Screen);
                false
            }
        }
    }

    /// What `from` said doesn't hold any more: answered, green again, room again.
    /// Whether that was the tab's word: what was told of it can be taken back.
    pub fn over(&mut self, from: Source) -> bool {
        let was_first = self.first().is_some_and(|it| it.from == from);
        self.words.retain(|it| it.from != from);
        self.known.retain(|it| it.from != from);
        if let Some((_, seen)) = &mut self.seen {
            seen.retain(|it| it.from != from);
        }
        was_first
    }

    /// The person looked at the tab. A second look forgets nothing.
    pub fn look(&mut self) {
        if !self.needs_you() {
            return;
        }
        for word in self.words.iter().filter(|it| it.from.stands()) {
            self.known.retain(|it| it.from != word.from);
            self.known.push(word.clone());
        }
        self.seen = Some((self.terminal.clone(), std::mem::take(&mut self.words)));
        self.terminal.seen();
    }

    /// Mark as Unread: what he last looked at is back, its words and since when;
    /// a plain mark where there was nothing, or the tab has gone on since.
    pub fn mark_unread(&mut self, now: Instant) {
        if self.needs_you() {
            return;
        }
        let seen = self.seen.take();
        let Some((mut terminal, words)) =
            seen.filter(|(terminal, words)| terminal.needs_attention() || !words.is_empty())
        else {
            return self.terminal.mark_unread();
        };
        if !self.terminal.is_working() {
            terminal.handle(Event::Stopped, Listening::new(true), now);
        }
        (self.terminal, self.words) = (terminal, words);
    }

    pub fn mark(&self) -> Mark {
        self.first().map_or(self.terminal.mark(), |it| it.mark)
    }

    /// What to say of it, where there is something to say.
    pub fn words(&self) -> Option<&str> {
        self.first().map_or(self.terminal.note(), |it| Some(&it.words))
    }

    /// Whose word the mark is. `None` for the terminal's.
    pub fn from(&self) -> Option<Source> {
        self.first().map(|it| it.from)
    }

    /// What `from` says that isn't over, and since when: also where the person has
    /// seen it and there is no mark for it.
    pub fn standing(&self, from: Source) -> Option<(&str, Instant)> {
        let all = self.words.iter().chain(&self.known);
        all.into_iter().find(|it| it.from == from).map(|it| (it.words.as_str(), it.since))
    }

    pub fn needs_you(&self) -> bool {
        self.mark() != Mark::None
    }

    /// Since when the first of those who wait does.
    pub fn waiting_since(&self) -> Option<Instant> {
        let waiting = self.words.iter().filter(|it| it.mark == Mark::Waiting);
        waiting.map(|it| it.since).chain(self.terminal.waiting_since()).min()
    }

    pub fn is_working(&self) -> bool {
        self.terminal.is_working()
    }

    pub fn working_since(&self) -> Option<Instant> {
        self.working
    }

    /// How far along, 0 to 100, where it is said.
    pub fn percent(&self) -> Option<u8> {
        self.terminal.percent()
    }

    /// Its state in words, for who can't see a dot or tell its colour.
    pub fn state(&self) -> &'static str {
        match self.mark() {
            Mark::Waiting => "Waiting for you",
            Mark::Failed => "Failed",
            Mark::Done => "Finished",
            Mark::None => self.terminal.words(),
        }
    }

    /// The word that is the tab's: the most urgent; of those who wait the one whose
    /// answer matters most, and of what happened the newest.
    fn first(&self) -> Option<&Word> {
        let key = |it: &&Word| match it.mark {
            Mark::Waiting => (it.mark, Some(Reverse(it.from)), 0),
            _ => (it.mark, None, it.order),
        };
        self.words.iter().max_by_key(key).filter(|it| it.mark >= self.terminal.mark())
    }
}

/// `waiting 4 min`, as every list of what waits says it.
pub fn waited(waits: Duration) -> String {
    let minutes = waits.as_secs() / 60;
    match (minutes / 60, minutes) {
        (_, 0) => "waiting <1 min".into(),
        (0, _) => format!("waiting {minutes} min"),
        (hours @ 1..24, _) => format!("waiting {hours} h {} min", minutes % 60),
        (hours, _) => format!("waiting {} d", hours / 24),
    }
}

/// How much waits, in the same words wherever it is counted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    pub waiting: usize,
    pub failed: usize,
    pub finished: usize,
}

impl Counts {
    pub fn of(marks: impl IntoIterator<Item = Mark>) -> Self {
        marks.into_iter().fold(Self::default(), |mut counts, mark| {
            match mark {
                Mark::Waiting => counts.waiting += 1,
                Mark::Failed => counts.failed += 1,
                Mark::Done => counts.finished += 1,
                Mark::None => {}
            }
            counts
        })
    }

    /// `2 waiting`, `1 failed`: what there is of, in the order it is dealt with.
    pub fn parts(&self) -> Vec<String> {
        let Self { waiting, failed, finished } = *self;
        let parts = [(waiting, "waiting"), (failed, "failed"), (finished, "finished")];
        let parts = parts.into_iter().filter(|(count, _)| *count > 0);
        parts.map(|(count, words)| format!("{count} {words}")).collect()
    }

    /// `2 waiting · 1 failed`, or that nothing does.
    pub fn words(&self) -> String {
        let parts = self.parts();
        if parts.is_empty() { "Nothing waiting".into() } else { parts.join(" · ") }
    }
}
