//! The words of a page under a pointer: which letter is where, what a word and
//! a line is, and what is to be marked for some of them.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use gpui::SharedString;
use overterm_pages::Letters;
use overterm_text::{Cancel, Finder, Rope};
use unicode_segmentation::UnicodeSegmentation as _;

/// A page's words. Their places in it are between two letters, from 0 on.
#[derive(Debug, Default)]
pub(crate) struct Words {
    text: String,
    /// Where each letter begins in `text`, and the end.
    starts: Vec<u32>,
    places: Vec<[f32; 4]>,
    /// What a screen reader says: as much as anybody listens to at once.
    said: SharedString,
}

/// In letters.
const SAID: usize = 20_000;

/// A part of a page's words, or a place between two letters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub(crate) struct Letter {
    pub page: usize,
    pub at: usize,
}

impl Words {
    pub fn of(letters: Letters) -> Self {
        let Letters { text, places } = letters;
        let mut starts: Vec<u32> = text.char_indices().map(|(at, _)| at as u32).collect();
        starts.push(text.len() as u32);
        let end = starts.get(SAID).map_or(text.len(), |end| *end as usize);
        let said = text[..end].to_owned().into();
        Self { text, starts, places, said }
    }

    pub fn said(&self) -> SharedString {
        self.said.clone()
    }

    /// In letters.
    pub fn len(&self) -> usize {
        self.places.len()
    }

    pub fn part(&self, range: &Range<usize>) -> &str {
        self.text.get(self.byte(range.start)..self.byte(range.end)).unwrap_or_default()
    }

    fn byte(&self, at: usize) -> usize {
        self.starts.get(at).map_or(self.text.len(), |byte| *byte as usize)
    }

    /// The letter at so many bytes.
    fn letter(&self, byte: usize) -> usize {
        self.starts.partition_point(|start| (*start as usize) < byte).min(self.len())
    }

    /// Whether some letter is there, and not only near.
    pub fn is_at(&self, [x, y]: [f32; 2]) -> bool {
        self.places.iter().any(|[left, top, right, bottom]| {
            (*left..*right).contains(&x) && (*top..*bottom).contains(&y)
        })
    }

    /// The letter nearest to a point: one in the same line before one that is
    /// nearer in another.
    fn nearest(&self, [x, y]: [f32; 2]) -> Option<usize> {
        let off = |[left, top, right, bottom]: &[f32; 4]| {
            let height = (bottom - top).max(1.0);
            let beside = (left - x).max(x - right).max(0.0) / height;
            let below = (top - y).max(y - bottom).max(0.0) / height;
            below * 8.0 + beside.min(5.0) + beside * 0.05
        };
        let near = self.places.iter().map(off).enumerate();
        near.min_by(|(_, a), (_, b)| a.partial_cmp(b).unwrap_or(Ordering::Equal)).map(|(at, _)| at)
    }

    /// The place between two letters nearest to a point.
    pub fn near(&self, point: [f32; 2]) -> usize {
        let Some(at) = self.nearest(point) else { return 0 };
        if self.is_end(at) {
            return at;
        }
        let middle = |at: usize| {
            let [left, top, right, bottom] = self.places[at];
            [f32::midpoint(left, right), f32::midpoint(top, bottom)]
        };
        // Which way the line goes: to the right, but not everywhere.
        let own = middle(at);
        let next = Some(at + 1).filter(|next| *next < self.len() && !self.is_end(*next));
        let before = at.checked_sub(1).filter(|before| !self.is_end(*before));
        let way = match (next.map(middle), before.map(middle)) {
            (Some(next), _) => [next[0] - own[0], next[1] - own[1]],
            (None, Some(before)) => [own[0] - before[0], own[1] - before[1]],
            (None, None) => [1.0, 0.0],
        };
        let way = if way == [0.0; 2] { [1.0, 0.0] } else { way };
        let along = (point[0] - own[0]) * way[0] + (point[1] - own[1]) * way[1];
        if along > 0.0 { at + 1 } else { at }
    }

    fn is_end(&self, at: usize) -> bool {
        self.part(&(at..at + 1)) == "\n"
    }

    pub fn line(&self, at: usize) -> Range<usize> {
        let byte = self.byte(at);
        let first = self.text[..byte].rfind('\n').map_or(0, |end| end + 1);
        let last = self.text[byte..].find('\n').map_or(self.text.len(), |end| byte + end);
        self.letter(first)..self.letter(last)
    }

    /// The word a point is on.
    pub fn word(&self, point: [f32; 2]) -> Range<usize> {
        let Some(at) = self.nearest(point) else { return 0..0 };
        let line = self.line(at);
        let (own, first) = (self.byte(at), self.byte(line.start));
        let mut words = self.part(&line).split_word_bound_indices();
        let word = words.find(|(start, word)| own < first + start + word.len());
        word.map_or(at..at, |(start, word)| {
            self.letter(first + start)..self.letter(first + start + word.len())
        })
    }

    /// What lies behind these letters: one for each of their lines.
    pub fn bars(&self, range: &Range<usize>) -> Vec<[f32; 4]> {
        let range = range.start.min(self.len())..range.end.min(self.len());
        let mut bars: Vec<[f32; 4]> = Vec::new();
        let mut is_new = true;
        for at in range {
            if self.is_end(at) {
                is_new = true;
                continue;
            }
            let one = self.places[at];
            match bars.last_mut() {
                Some(bar) if !is_new => {
                    *bar = [
                        bar[0].min(one[0]),
                        bar[1].min(one[1]),
                        bar[2].max(one[2]),
                        bar[3].max(one[3]),
                    ];
                }
                _ => bars.push(one),
            }
            is_new = false;
        }
        bars
    }

    /// The places of what is looked for; a line's end is a space there.
    pub fn found(&self, finder: &Finder, most: usize) -> Vec<Range<usize>> {
        let text = Rope::from(self.text.replace('\n', " "));
        let found = finder.find_all(&text, 0..text.len(), most, &Cancel::default());
        found.matches.iter().map(|one| self.letter(one.start)..self.letter(one.end)).collect()
    }
}

/// The words of the pages somebody was at, as long as there is room.
#[derive(Default)]
pub(crate) struct Library {
    all: HashMap<usize, (Arc<Words>, u64)>,
    /// All their letters.
    count: usize,
    /// Rises with every use.
    clock: u64,
}

/// Letters of all pages: some twenty bytes each.
const MOST: usize = 4_000_000;

impl Library {
    pub fn has(&self, page: usize) -> bool {
        self.all.contains_key(&page)
    }

    pub fn get(&mut self, page: usize) -> Option<Arc<Words>> {
        self.clock += 1;
        let (words, used) = self.all.get_mut(&page)?;
        *used = self.clock;
        Some(Arc::clone(words))
    }

    pub fn put(&mut self, page: usize, words: Words) {
        self.clock += 1;
        self.count += words.len();
        if let Some((old, _)) = self.all.insert(page, (Arc::new(words), self.clock)) {
            self.count -= old.len();
        }
        while self.count > MOST && self.all.len() > 1 {
            let oldest = self.all.iter().min_by_key(|(_, (_, used))| *used);
            let Some(page) = oldest.map(|(page, _)| *page) else { return };
            self.count -= self.all.remove(&page).map_or(0, |(words, _)| words.len());
        }
    }
}

#[cfg(test)]
mod tests {
    use overterm_text::Query;

    use super::*;

    /// Letters of 10 × 20 points, lines of 30.
    fn words(text: &str) -> Words {
        let mut at = [0.0, 0.0];
        let places = text.chars().map(|letter| {
            let place = [at[0], at[1], at[0] + 10.0, at[1] + 20.0];
            at = if letter == '\n' { [0.0, at[1] + 30.0] } else { [at[0] + 10.0, at[1]] };
            place
        });
        let places = places.collect();
        Words::of(Letters { text: text.into(), places })
    }

    #[test]
    fn the_letter_under_a_pointer_and_the_one_near_it() {
        let words = words("éa bc\ndef");
        assert_eq!([[1.0, 5.0], [9.0, 5.0], [31.0, 5.0]].map(|at| words.near(at)), [0, 1, 3]);
        // Past a line's end, however far, and between two of them.
        assert_eq!(words.near([900.0, 5.0]), 5);
        assert_eq!(words.near([900.0, 35.0]), 9);
        assert_eq!([22.0, 28.0].map(|y| words.near([1.0, y])), [0, 6]);
        assert_eq!(words.near([12.0, 500.0]), 7);
        assert!(words.is_at([12.0, 5.0]) && !words.is_at([60.0, 5.0]));
        assert_eq!(Words::default().near([1.0, 1.0]), 0);
    }

    #[test]
    fn a_line_from_the_right_is_pointed_at_from_there() {
        let mut words = words("abc");
        for (at, place) in words.places.iter_mut().enumerate() {
            (place[0], place[2]) = (20.0 - at as f32 * 10.0, 30.0 - at as f32 * 10.0);
        }
        assert_eq!([[29.0, 5.0], [21.0, 5.0], [1.0, 5.0]].map(|at| words.near(at)), [0, 1, 3]);
    }

    #[test]
    fn words_and_lines() {
        let words = words("éa, don't\nde_f 日本");
        let word = |x: f32, y: f32| words.part(&words.word([x, y])).to_owned();
        assert_eq!([word(11.0, 5.0), word(21.0, 5.0), word(71.0, 5.0)], ["éa", ",", "don't"]);
        assert_eq!([word(5.0, 35.0), word(51.0, 35.0)], ["de_f", "日"]);
        assert_eq!([0, 9, 10, 17].map(|at| words.line(at)), [0..9, 0..9, 10..17, 10..17]);
        assert_eq!(Words::default().line(0), 0..0);
        assert_eq!(words.part(&(0..99)), words.text);
    }

    #[test]
    fn what_is_marked_is_a_bar_for_each_line() {
        let words = words("abc\ndef");
        assert_eq!(words.bars(&(1..6)), [[10., 0., 30., 20.], [0., 30., 20., 50.]]);
        assert_eq!(words.bars(&(0..usize::MAX)).len(), 2);
        assert!(words.bars(&(2..2)).is_empty());
    }

    #[test]
    fn what_is_looked_for_goes_on_in_the_next_line() {
        let query = |text: &str| Query { text: text.into(), ..Query::default() };
        let finder = |text| Finder::new(&query(text)).unwrap().unwrap();
        let words = words("Über den\nWolken, ÜBER");
        assert_eq!(words.found(&finder("über"), 9), [0..4, 17..21]);
        let one = |range: Range<usize>| vec![range];
        assert_eq!(words.found(&finder("über"), 1), one(0..4));
        assert_eq!(words.found(&finder("den wolken"), 9), one(5..15));
    }

    #[test]
    fn a_library_keeps_what_was_used_last() {
        let mut library = Library::default();
        let page = || words(&"a".repeat(1_000_000));
        (0..4).for_each(|number| library.put(number, page()));
        assert!(library.get(0).is_some());
        library.put(4, page());
        assert!(library.has(0) && !library.has(1) && library.has(4));
        library.put(4, words("b"));
        assert_eq!((library.count, library.all.len()), (3_000_001, 4));
    }
}
