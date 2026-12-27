//! Looking for words in a document: page after page from the one that is seen,
//! round its end, as its pages are read.

use std::collections::BTreeMap;
use std::ops::Range;

use overterm_text::{Finder, Query};

use super::words::{Letter, Words};

/// More are counted as "100000+", and not looked for.
const MOST: usize = 100_000;

#[derive(Default)]
pub(crate) struct Search {
    query: Query,
    /// What the pattern has wrong with it.
    error: Option<String>,
    finder: Option<Finder>,
    pages: usize,
    /// Where the looking began: the first match is the one after it, however
    /// the query changes.
    pub origin: Letter,
    /// Pages that were gone through, from the origin's on.
    done: usize,
    /// By page, in their order in it.
    found: BTreeMap<usize, Vec<Range<usize>>>,
    count: usize,
    /// Which of a page's.
    chosen: Option<(usize, usize)>,
    /// There were letters to look through.
    has_text: bool,
}

/// A match: its page, and which letters of it.
pub(crate) type Match = (usize, Range<usize>);

impl Search {
    /// Of a document with so many pages, from its beginning again.
    pub fn new(query: Query, pages: usize, origin: Letter) -> Self {
        let (finder, error) = match Finder::new(&query) {
            Ok(finder) => (finder, None),
            Err(error) => (None, Some(error)),
        };
        Self { query, error, finder, pages, origin, ..Self::default() }
    }

    pub fn query(&self) -> &Query {
        &self.query
    }

    pub fn is_wrong(&self) -> bool {
        self.error.is_some()
    }

    pub fn is_done(&self) -> bool {
        self.finder.is_none() || self.done >= self.pages || self.count >= MOST
    }

    /// The page whose words are wanted.
    pub fn next(&self) -> Option<usize> {
        self.ahead().next()
    }

    /// Those it goes through from now on, in their order.
    pub fn ahead(&self) -> impl Iterator<Item = usize> + use<> {
        let done = if self.is_done() { self.pages } else { self.done };
        let (first, pages) = (self.origin.page, self.pages);
        (done..pages).map(move |at| (first + at) % pages)
    }

    /// The words of that page; none if they can't be read. Whether the first
    /// match was among them.
    pub fn look(&mut self, words: Option<&Words>) -> bool {
        let (Some(page), Some(finder)) = (self.next(), &self.finder) else { return false };
        self.done += 1;
        let words = words.filter(|words| words.len() > 0);
        self.has_text |= words.is_some();
        let found = words.map_or(Vec::new(), |words| words.found(finder, MOST - self.count));
        let had_one = self.chosen.is_some();
        if !found.is_empty() {
            self.count += found.len();
            if !had_one {
                let from = if page == self.origin.page { self.origin.at } else { 0 };
                let first = found.partition_point(|one| one.start < from);
                self.chosen = (first < found.len()).then_some((page, first));
            }
            self.found.insert(page, found);
        }
        if self.chosen.is_none() && self.is_done() {
            // All there is lies before where it began, on that page.
            self.chosen = self.found.keys().next().map(|page| (*page, 0));
        }
        !had_one && self.chosen.is_some()
    }

    pub fn chosen(&self) -> Option<Match> {
        let (page, at) = self.chosen?;
        Some((page, self.found.get(&page)?.get(at)?.clone()))
    }

    /// The next one, or the one before it; round the end.
    pub fn step(&mut self, is_next: bool) {
        let Some((page, at)) = self.chosen else { return };
        let count = self.found.get(&page).map_or(0, Vec::len);
        let last = |(page, all): (&usize, &Vec<_>)| (*page, all.len().saturating_sub(1));
        self.chosen = if is_next && at + 1 < count {
            Some((page, at + 1))
        } else if is_next {
            let next = self.found.range(page + 1..).next().or_else(|| self.found.iter().next());
            next.map(|(page, _)| (*page, 0))
        } else if at > 0 {
            Some((page, at - 1))
        } else {
            let before = self.found.range(..page).next_back().or_else(|| self.found.iter().last());
            before.map(last)
        };
    }

    /// Those on a page.
    pub fn on(&self, page: usize) -> &[Range<usize>] {
        self.found.get(&page).map_or(&[], Vec::as_slice)
    }

    /// "3/12", "3/40…" while there may be more.
    pub fn words(&self) -> String {
        if self.query.text.is_empty() {
            return String::new();
        }
        if self.is_wrong() {
            return "Not a pattern".to_owned();
        }
        let Some((page, at)) = self.chosen else {
            return match (self.is_done(), self.has_text) {
                (false, _) => "…",
                (true, true) => "No results",
                (true, false) => "No text in it",
            }
            .to_owned();
        };
        let before: usize = self.found.range(..page).map(|(_, all)| all.len()).sum();
        let more = match (self.count >= MOST, self.is_done()) {
            (true, _) => "+",
            (false, false) => "…",
            (false, true) => "",
        };
        format!("{}/{}{more}", before + at + 1, self.count)
    }
}

#[cfg(test)]
mod tests {
    use overterm_pages::Letters;

    use super::*;

    fn words(text: &str) -> Words {
        Words::of(Letters { text: text.into(), places: vec![[0.0; 4]; text.chars().count()] })
    }

    fn search(text: &str, origin: Letter) -> Search {
        Search::new(Query { text: text.into(), ..Query::default() }, PAGES.len(), origin)
    }

    const PAGES: [&str; 4] = ["a b a", "b", "a", "a a"];

    #[test]
    fn it_goes_round_from_where_somebody_is() {
        let mut search = search("a", Letter { page: 2, at: 1 });
        assert_eq!((search.words(), search.next()), ("…".into(), Some(2)));
        // The one on this page is before it.
        assert!(!search.look(Some(&words(PAGES[2]))));
        assert!(search.look(Some(&words(PAGES[3]))));
        assert_eq!((search.chosen(), search.words()), (Some((3, 0..1)), "2/3…".into()));
        while let Some(page) = search.next() {
            assert!(!search.look(Some(&words(PAGES[page]))));
        }
        assert_eq!(search.words(), "4/5");
        let mut step = |is_next| {
            search.step(is_next);
            search.chosen().unwrap()
        };
        assert_eq!([step(true), step(true), step(true)], [(3, 2..3), (0, 0..1), (0, 4..5)]);
        assert_eq!([step(false), step(false), step(true)], [(0, 0..1), (3, 2..3), (0, 0..1)]);
        assert_eq!((search.on(0).len(), search.on(1).len()), (2, 0));
    }

    #[test]
    fn what_is_only_before_it_is_found_last() {
        let mut one = search("a", Letter { page: 0, at: 9 });
        assert!(!one.look(Some(&words(PAGES[0]))) && !one.look(None) && !one.look(None));
        assert!(one.look(None));
        assert_eq!((one.chosen(), one.words()), (Some((0, 0..1)), "1/2".into()));
    }

    #[test]
    fn nothing_is_said_in_words() {
        let all = |mut search: Search, text: Option<&str>| {
            while search.next().is_some() {
                search.look(text.map(words).as_ref());
            }
            search.step(true);
            search.words()
        };
        let start = Letter { page: 0, at: 0 };
        assert_eq!(all(search("x", start), Some("a")), "No results");
        assert_eq!(all(search("x", start), Some("")), "No text in it");
        assert_eq!(all(search("x", start), None), "No text in it");
        assert_eq!(all(search("", start), Some("a")), "");
        let query = Query { text: "(".into(), regex: true, ..Query::default() };
        assert_eq!(all(Search::new(query, 4, start), Some("a")), "Not a pattern");
    }
}
