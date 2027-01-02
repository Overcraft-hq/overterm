//! The conversations that can be picked up again in a checkout, whichever agent had
//! them: the newest first, those that a few words are in, and which of them a tab has
//! now.

use std::collections::HashSet;
use std::path::PathBuf;

use icu_normalizer::DecomposingNormalizerBorrowed;
use icu_normalizer::properties::CanonicalCombiningClassMapBorrowed;
use jiff::Timestamp;
use overterm_activity::agent::Agent;
use overterm_usage::conversations::Found;
use overterm_usage::opencode::Kept;
use overterm_usage::{self as usage, place};

use crate::start::is_conversation;

/// The agents whose conversations are listed.
pub const LISTED: [Agent; 3] = [Agent::Claude, Agent::Codex, Agent::Opencode];

/// So many at once. Each time that the person asks for older ones, so many more.
pub const PAGE: usize = 60;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    pub agent: Agent,
    /// By which the agent goes on with it ([`crate::start::Conversation::Named`]).
    pub id: String,
    /// Where it was started, and has to be started again.
    pub folder: String,
    pub title: Option<String>,
    /// What was asked last.
    pub request: Option<String>,
    pub updated: Timestamp,
    /// It can be read back from there. opencode has none.
    pub log: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Listing {
    /// The newest first.
    pub conversations: Vec<Listed>,
    /// There are older ones, or there may be.
    pub has_more: bool,
    /// opencode has a database that couldn't be read. Its conversations aren't none.
    pub is_without_opencode: bool,
}

impl Listing {
    /// The `most` newest of all. `opencode`: what its database says; `None` when it
    /// couldn't be read, nothing in it when there is none.
    pub fn of(logs: Found, opencode: Option<(Vec<Kept>, bool)>, most: usize) -> Self {
        let mut has_more = logs.has_more || logs.is_cancelled;
        let logs = logs.conversations.into_iter().map(|it| Listed {
            agent: match it.agent {
                usage::Agent::Claude => Agent::Claude,
                usage::Agent::Codex => Agent::Codex,
            },
            id: it.id,
            folder: it.folder,
            title: it.title,
            request: it.request,
            updated: it.updated,
            log: Some(it.log),
        });
        let is_without_opencode = opencode.is_none();
        let (opencode, has_more_of_opencode) = opencode.unwrap_or_default();
        has_more |= has_more_of_opencode;
        let opencode = opencode.into_iter().map(|it| Listed {
            agent: Agent::Opencode,
            id: it.id,
            folder: it.folder,
            title: it.title,
            request: it.request,
            updated: it.updated,
            log: None,
        });
        let mut conversations: Vec<Listed> = logs.chain(opencode).collect();
        // What is no name of the agent's it wouldn't be given.
        conversations.retain(|it| is_conversation(it.agent, &it.id) == Ok(true));
        conversations.sort_by_key(|it| std::cmp::Reverse(it.updated));
        has_more |= conversations.len() > most;
        conversations.truncate(most);
        Self { conversations, has_more, is_without_opencode }
    }

    /// What is said where nothing is listed for `folder`, as it is shown.
    pub fn nothing(&self, folder: &str) -> String {
        let read = &LISTED[..if self.is_without_opencode { 2 } else { 3 }];
        let nothing = format!("No {} sessions in {folder} yet", names(read));
        match self.is_without_opencode {
            true => format!("{nothing}. opencode's couldn't be read."),
            false => nothing,
        }
    }
}

/// The agents whose conversations nobody lists. It is said, and nobody has to wonder.
pub const UNREAD: &str = "pi's and Gemini CLI's conversations aren't listed here.";

/// `Claude, Codex or opencode`.
fn names(agents: &[Agent]) -> String {
    let names: Vec<&str> = agents.iter().map(|agent| agent.name()).collect();
    match names.split_last() {
        Some((last, others)) if !others.is_empty() => format!("{} or {last}", others.join(", ")),
        _ => names.concat(),
    }
}

/// A few words that a conversation is looked for by.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Filter {
    words: Vec<String>,
}

impl Filter {
    pub fn new(typed: &str) -> Self {
        Self { words: typed.split_whitespace().map(str::to_owned).collect() }
    }

    /// It keeps everything.
    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    /// Whether each word is in its title, its request, its folder or its agent's
    /// name, however it is written: `cafe` finds `Café`.
    pub fn keeps(&self, it: &Listed) -> bool {
        if self.words.is_empty() {
            return true;
        }
        let texts = [it.title.as_deref(), it.request.as_deref(), Some(&it.folder)];
        let texts = texts.into_iter().flatten().chain([it.agent.name()]);
        let text = plain(&texts.collect::<Vec<_>>().join("\n"));
        self.words.iter().all(|word| text.contains(&plain(word)))
    }

    /// What is said where it keeps nothing. A word that names an agent says whose
    /// there are none of.
    pub fn nothing(&self) -> String {
        let named = |word: &String| {
            let word = word.to_lowercase();
            Agent::ALL.into_iter().find(|it| it.name().to_lowercase() == word)
        };
        let rest = self.words.iter().filter(|word| named(word).is_none());
        let rest = rest.map(String::as_str).collect::<Vec<_>>().join(" ");
        match self.words.iter().find_map(named) {
            None => format!("No session matches “{}”", self.words.join(" ")),
            Some(agent) if !LISTED.contains(&agent) => {
                format!("{}'s conversations aren't listed here.", agent.product())
            }
            Some(agent) if rest.is_empty() => format!("No {} sessions here", agent.name()),
            Some(agent) => format!("No {} session matches “{rest}”", agent.name()),
        }
    }
}

/// Without case and accents.
fn plain(text: &str) -> String {
    let marks = CanonicalCombiningClassMapBorrowed::new();
    let lower = text.to_lowercase();
    let apart = DecomposingNormalizerBorrowed::new_nfd().normalize(&lower);
    apart.chars().filter(|char| marks.get_u8(*char) == 0).collect()
}

/// An agent that runs in a tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Running<T> {
    pub tab: T,
    pub agent: Agent,
    pub folder: String,
    /// Its conversation, where its process or its command line says it.
    pub conversation: Option<String>,
    pub since: Option<Timestamp>,
}

/// The tab that each of `listed` runs in, in their order.
///
/// An agent whose conversation is known has that one. One whose isn't has the newest of
/// its folder that is nobody else's and that was written to since the agent runs, if it
/// is the only such agent there: of two nobody can say which has which.
pub fn tabs<T: Clone>(listed: &[Listed], running: &[Running<T>]) -> Vec<Option<T>> {
    let mut tabs = vec![None; listed.len()];
    let mut place = |at: Option<usize>, it: &Running<T>| {
        if let Some(at) = at {
            tabs[at].get_or_insert_with(|| it.tab.clone());
        }
    };
    let is_its = |it: &Running<T>, one: &Listed| {
        one.agent == it.agent && it.conversation.as_ref() == Some(&one.id)
    };
    for it in running {
        place(listed.iter().position(|one| is_its(it, one)), it);
    }
    let known: HashSet<(Agent, &str)> =
        running.iter().filter_map(|it| Some((it.agent, it.conversation.as_deref()?))).collect();
    let is_there = |it: &Running<T>, agent: Agent, folder: &str| {
        it.agent == agent && place::key(&it.folder) == place::key(folder)
    };
    for it in running.iter().filter(|it| it.conversation.is_none()) {
        let others = running.iter().filter(|other| other.conversation.is_none());
        if others.filter(|other| is_there(other, it.agent, &it.folder)).count() > 1 {
            continue;
        }
        let is_free = |one: &Listed| {
            is_there(it, one.agent, &one.folder) && !known.contains(&(one.agent, one.id.as_str()))
        };
        let newest = listed.iter().position(is_free);
        let is_older = |at: &usize| it.since.is_some_and(|since| listed[*at].updated < since);
        place(newest.filter(|at| !is_older(at)), it);
    }
    tabs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: usize) -> String {
        format!("0199a1b2-0000-7000-8000-00000000000{n}")
    }

    fn at(minute: i64) -> Timestamp {
        Timestamp::from_second(1_798_000_000 + minute * 60).unwrap()
    }

    fn listed(agent: Agent, n: usize, folder: &str) -> Listed {
        let updated = at(n as i64);
        let id = if agent == Agent::Opencode { format!("ses_{n}") } else { id(n) };
        let (title, request) = (None, Some("make it green".to_owned()));
        Listed { agent, id, folder: folder.to_owned(), title, request, updated, log: None }
    }

    fn found(agent: usage::Agent, id: &str, minute: i64) -> usage::conversations::Conversation {
        usage::conversations::Conversation {
            agent,
            id: id.to_owned(),
            folder: "/src/shop".to_owned(),
            title: None,
            request: Some("one".to_owned()),
            updated: at(minute),
            log: "/logs/one.jsonl".into(),
        }
    }

    fn opencode(id: &str, minute: i64) -> Kept {
        let (title, folder) = (Some("two".to_owned()), "/src/shop".to_owned());
        Kept { id: id.to_owned(), folder, title, request: None, updated: at(minute) }
    }

    #[test]
    fn all_agents_the_newest_first() {
        let logs = || Found {
            conversations: vec![
                found(usage::Agent::Codex, &id(1), 5),
                found(usage::Agent::Claude, "--dangerously", 4),
                found(usage::Agent::Claude, &id(2), 1),
            ],
            ..Found::default()
        };
        let database = || vec![opencode("ses_a", 6), opencode("-c", 6), opencode("ses_b", 3)];
        let ids = |listing: &Listing| {
            let ids = listing.conversations.iter().map(|it| it.id.clone());
            ids.collect::<Vec<_>>()
        };
        let all = Listing::of(logs(), Some((database(), false)), 4);
        assert_eq!(ids(&all), ["ses_a".to_owned(), id(1), "ses_b".to_owned(), id(2)]);
        assert!(!all.has_more && !all.is_without_opencode);
        assert_eq!(all.conversations[1].log, Some("/logs/one.jsonl".into()));
        let some = Listing::of(logs(), Some((database(), false)), 3);
        assert_eq!((ids(&some).len(), some.has_more), (3, true));
        for (logs, database) in [
            (Found { has_more: true, ..Found::default() }, Vec::new()),
            (Found { is_cancelled: true, ..Found::default() }, Vec::new()),
            (Found::default(), database()),
        ] {
            assert!(Listing::of(logs, Some((database, true)), 60).has_more);
        }
    }

    #[test]
    fn where_there_is_nothing_it_says_whose_were_looked_for() {
        let nothing = Listing::of(Found::default(), Some(Default::default()), 60);
        assert_eq!(nothing.nothing("shop"), "No Claude, Codex or opencode sessions in shop yet");
        let unread = Listing::of(Found::default(), None, 60);
        let words = "No Claude or Codex sessions in shop yet. opencode's couldn't be read.";
        assert_eq!(unread.nothing("shop"), words);
    }

    #[test]
    fn a_few_words_find_it() {
        let mut one = listed(Agent::Claude, 1, "/src/Kahvecı");
        one.title = Some("Ödeme sayfası: Café".to_owned());
        for (words, is_kept) in [
            ("", true),
            ("  ", true),
            ("green", true),
            ("GREEN odeme", true),
            ("cafe sayfası", true),
            ("cafe\u{301}", true),
            ("claude kahve", true),
            ("green tea", false),
            ("codex", false),
            // Not over the end of one text into the next.
            ("greensrc", false),
        ] {
            assert_eq!(Filter::new(words).keeps(&one), is_kept, "{words}");
        }
        one.title = Some("İstanbul".to_owned());
        assert!(Filter::new("istanbul").keeps(&one));
    }

    #[test]
    fn words_that_find_nothing_say_what_they_looked_for() {
        for (typed, said) in [
            ("tea  green", "No session matches “tea green”"),
            ("claude", "No Claude sessions here"),
            ("Opencode tea", "No opencode session matches “tea”"),
            ("gemini tea", "Gemini CLI's conversations aren't listed here."),
        ] {
            assert_eq!(Filter::new(typed).nothing(), said, "{typed}");
        }
    }

    #[test]
    fn a_tab_has_its_own_conversation_and_no_other() {
        use Agent::{Claude, Codex};
        let shop = "/src/shop";
        let all = [
            listed(Claude, 5, shop),
            listed(Codex, 4, shop),
            listed(Claude, 3, shop),
            listed(Claude, 2, "/src/blog"),
        ];
        let running = |tab: u8, agent, folder: &str, conversation: Option<usize>| {
            let conversation = conversation.map(id);
            Running { tab, agent, folder: folder.to_owned(), conversation, since: None }
        };
        let is = |agents: &[Running<u8>], expected: [Option<u8>; 4]| {
            assert_eq!(tabs(&all, agents), expected, "{agents:?}");
        };
        is(&[], [None; 4]);
        is(&[running(1, Claude, shop, None)], [Some(1), None, None, None]);
        is(&[running(1, Claude, "/src/shop/", Some(3))], [None, None, Some(1), None]);
        let both = [running(1, Claude, shop, None), running(2, Claude, shop, Some(5))];
        is(&both, [Some(2), None, Some(1), None]);
        // Two of whom nobody knows more, and one that has written nothing yet.
        is(&[running(1, Claude, shop, None), running(2, Claude, shop, None)], [None; 4]);
        let other = [running(1, Claude, shop, Some(9)), running(2, Codex, shop, None)];
        is(&other, [None, Some(2), None, None]);
        let two = [running(1, Claude, shop, None), running(2, Claude, "/src/blog", None)];
        is(&two, [Some(1), None, None, Some(2)]);
        // It runs since a moment ago: what is there is another's, from before.
        let new = Running { since: Some(at(6)), ..running(1, Claude, shop, None) };
        is(std::slice::from_ref(&new), [None; 4]);
        is(&[Running { since: Some(at(5)), ..new }], [Some(1), None, None, None]);
    }
}
