//! All that waits for the person, in one list: what each tab asks or says, and what
//! can be done of it there.
//!
//! An answer is offered only where it is certain what it answers. Everything else is
//! a line that leads to the tab.

use std::time::Instant;

use overterm_activity::agent::Agent;

use crate::attention::{Attention, Counts, Mark, Source, waited};
use crate::question::{Asks, Question};
use crate::screen::Screen;

/// A tab, as whoever has it hands it in.
pub struct Tab<'a, Id> {
    pub id: Id,
    pub title: &'a str,
    pub attention: &'a Attention,
    /// The one that runs in the pane that asks. In a shell a reply would be a command.
    pub agent: Option<Agent>,
    /// What that pane shows. Asked for only where the tab waits.
    pub screen: &'a dyn Fn() -> Option<Screen>,
    /// What the agent's hooks say that it asks to run: `Bash: make test`.
    pub tool: Option<&'a str>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Card<Id> {
    pub id: Id,
    /// The tab, and what it asks for: `shop wants to make this edit`.
    pub headline: String,
    pub mark: Mark,
    /// What it says, where that is more than its mark.
    pub words: Option<String>,
    pub since: Option<Instant>,
    /// What the agent asks to run, in its hooks' words. The answers are the screen's.
    pub tool: Option<String>,
    pub answer: Answer,
    /// What else can be done of it from here.
    pub offers: Vec<Offer>,
}

/// The list, and the card that the keys are on.
#[derive(Debug, Clone)]
pub struct Inbox<Id> {
    cards: Vec<Card<Id>>,
    highlighted: Option<Id>,
}

/// How a card is answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    /// It asks nothing.
    None,
    /// The write that an agent asked Overterm's tools for has its own yes and no.
    Tool,
    /// With one of its choices.
    Question(Box<Question>),
    /// In words, which its agent takes.
    Words(Agent),
    /// In its pane, by whoever has read it there. So is every write that Terraform
    /// is asked for.
    InPane,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Offer {
    /// A cluster's failure, for an agent to explain.
    AskWhy,
    /// The checks' log, and an agent that mends it.
    Checks,
    Disk,
    LeftBehind,
    /// It is let go of from the list, as if the person had looked at the tab.
    Dismiss,
}

/// A key of the Inbox's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Answer,
    Always,
    Deny,
}

/// These wait, though the person has seen them and their tab has no mark.
const STANDING: [Source; 3] = [Source::Tool, Source::Terraform, Source::Checks];

impl<Id: Copy> Card<Id> {
    /// `None` for a tab that has nothing to say.
    fn of(tab: &Tab<Id>) -> Option<Self> {
        let attention = tab.attention;
        let standing = |from| attention.standing(from).map(|(words, _)| words);
        if !attention.needs_you() && STANDING.iter().all(|it| standing(*it).is_none()) {
            return None;
        }
        let (tool, terraform) = (standing(Source::Tool), standing(Source::Terraform));
        let (mark, words) = match (tool.or(terraform), attention.mark()) {
            (Some(words), _) => (Mark::Waiting, Some(words)),
            (None, Mark::None) => (Mark::Failed, standing(Source::Checks)),
            (None, mark) => (mark, attention.words()),
        };
        let answer = match mark {
            _ if tool.is_some() => Answer::Tool,
            _ if terraform.is_some() => Answer::InPane,
            Mark::Waiting => read(tab),
            _ => Answer::None,
        };
        let title = tab.title;
        let headline = match (&answer, words) {
            (Answer::Question(question), _) => format!("{title} {}", question.summary()),
            (Answer::InPane, Some(words)) if terraform.is_some() => format!("{title} {words}"),
            (_, Some(words)) => format!("{title} — {words}"),
            (_, None) => title.to_owned(),
        };
        let is_asked = matches!(answer, Answer::Question(_) | Answer::Words(_) | Answer::InPane)
            && terraform.is_none();
        Some(Self {
            id: tab.id,
            headline,
            mark,
            words: words.map(str::to_owned),
            since: since(attention).filter(|_| mark == Mark::Waiting),
            tool: tab.tool.filter(|_| is_asked).map(str::to_owned),
            offers: offers(attention, mark),
            answer,
        })
    }

    /// The number of the choice that `key` takes, where the card has a button for it.
    /// What the marked one is needs no second button.
    pub fn choice(&self, key: Key) -> Option<u8> {
        let Answer::Question(question) = &self.answer else { return None };
        let marked = question.marked();
        let choice = match key {
            Key::Answer => return Some(marked.number),
            Key::Always => question.always(),
            Key::Deny => question.deny(),
        };
        choice.filter(|it| *it != marked).map(|it| it.number)
    }

    /// `waiting 4 min`.
    pub fn waited(&self, now: Instant) -> Option<String> {
        self.since.map(|it| waited(now.saturating_duration_since(it)))
    }

    /// Who waits comes first, the longest before the others; then what failed, then
    /// what is done.
    fn place(&self) -> (u8, Option<Instant>) {
        let rank = match self.mark {
            Mark::Waiting => 0,
            Mark::Failed => 1,
            Mark::Done | Mark::None => 2,
        };
        (rank, self.since)
    }
}

/// What its pane asks, and how that is answered.
fn read<Id>(tab: &Tab<Id>) -> Answer {
    let Some(asks) = (tab.screen)().map(|it| it.asks()) else { return Answer::InPane };
    match (asks, tab.agent) {
        (Asks::Question(question), _) if question.terraform.is_none() => {
            Answer::Question(Box::new(question))
        }
        (asks, Some(agent)) if asks.takes_words() => Answer::Words(agent),
        _ => Answer::InPane,
    }
}

fn since(attention: &Attention) -> Option<Instant> {
    let standing = [Source::Tool, Source::Terraform].map(|it| attention.standing(it));
    let standing = standing.into_iter().flatten().map(|(_, since)| since);
    standing.chain(attention.waiting_since()).min()
}

fn offers(attention: &Attention, mark: Mark) -> Vec<Offer> {
    let from = attention.from();
    let is_cluster = attention.standing(Source::Cluster).is_some();
    // These go by themselves when what they say is over.
    let goes = is_cluster
        || STANDING.iter().any(|it| attention.standing(*it).is_some())
        || from == Some(Source::LeftBehind);
    [
        (is_cluster, Offer::AskWhy),
        (attention.standing(Source::Checks).is_some(), Offer::Checks),
        (from == Some(Source::Disk), Offer::Disk),
        (from == Some(Source::LeftBehind), Offer::LeftBehind),
        (matches!(mark, Mark::Done | Mark::Failed) && !goes, Offer::Dismiss),
    ]
    .into_iter()
    .filter_map(|(is_there, offer)| is_there.then_some(offer))
    .collect()
}

impl<Id> Default for Inbox<Id> {
    fn default() -> Self {
        Self { cards: Vec::new(), highlighted: None }
    }
}

impl<Id: Copy + PartialEq> Inbox<Id> {
    /// What the tabs say now, in their order. Whether the list is another than before.
    pub fn update<'a>(&mut self, tabs: impl IntoIterator<Item = &'a Tab<'a, Id>>) -> bool
    where
        Id: 'a,
    {
        let mut cards: Vec<Card<Id>> = tabs.into_iter().filter_map(Card::of).collect();
        cards.sort_by_key(Card::place);
        let is_there = |id: &Id| cards.iter().any(|it| it.id == *id);
        // The keys stay on their card, wherever it goes.
        let highlighted =
            self.highlighted.filter(is_there).or_else(|| cards.first().map(|it| it.id));
        let is_other = cards != self.cards || highlighted != self.highlighted;
        *self = Self { cards, highlighted };
        is_other
    }

    pub fn cards(&self) -> &[Card<Id>] {
        &self.cards
    }

    pub fn highlighted(&self) -> Option<&Card<Id>> {
        self.cards.iter().find(|it| Some(it.id) == self.highlighted)
    }

    /// So many cards on, round and round.
    pub fn go(&mut self, by: isize) {
        let at = self.cards.iter().position(|it| Some(it.id) == self.highlighted).unwrap_or(0);
        if let Ok(many @ 1..) = isize::try_from(self.cards.len()) {
            self.highlighted = Some(self.cards[(at as isize + by).rem_euclid(many) as usize].id);
        }
    }

    pub fn counts(&self) -> Counts {
        Counts::of(self.cards.iter().map(|it| it.mark))
    }

    /// Whether something else waits after `answered` was: until then the keys stay in
    /// the list, and then they are the terminal's again.
    pub fn others_wait(&self, answered: Id) -> bool {
        self.cards.iter().any(|it| it.id != answered && it.mark == Mark::Waiting)
    }

    /// Those that Clear Finished lets go of.
    pub fn finished(&self) -> impl Iterator<Item = Id> {
        self.cards.iter().filter(|it| it.offers.contains(&Offer::Dismiss)).map(|it| it.id)
    }
}
