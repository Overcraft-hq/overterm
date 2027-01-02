//! The rows that were read, as long as they are near to what is seen.

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

use overterm_table::Row;

/// Rows of a page.
pub(crate) const PAGE: u64 = 32;

/// Pages, and what they may take together: rows can be long.
const MOST: usize = 40;
const BYTES: usize = 64 << 20;

#[derive(Debug, Default)]
pub(crate) struct Pages {
    all: BTreeMap<u64, Page>,
    /// Those of another state of the table came too late.
    state: usize,
}

#[derive(Debug, Default)]
struct Page {
    rows: Arc<[Row]>,
    /// The state of the table that they are of.
    state: usize,
    /// Up to here it was read, or tried to be: never twice, for a file that
    /// can't be read stays one, and it is a new table once it changes.
    until: u64,
    #[cfg(any(test, feature = "diagnose"))]
    is_waited_for: bool,
}

/// A page that isn't here: to be read, and given back with what it says.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Missing {
    pub page: u64,
    pub rows: Range<u64>,
    state: usize,
}

impl Pages {
    /// None of them is right any more. They stay until the right ones are here,
    /// or a table would flicker each time its file is written.
    pub fn forget(&mut self) {
        self.state += 1;
        for page in self.all.values_mut() {
            page.until = 0;
        }
    }

    pub fn row(&self, row: u64) -> Option<&Row> {
        self.all.get(&(row / PAGE))?.rows.get((row % PAGE) as usize)
    }

    /// What of these rows is to be read, and a page before and after. `known`:
    /// how many there are by now.
    pub fn missing(&mut self, seen: &Range<u64>, known: u64) -> Vec<Missing> {
        let near = (seen.start / PAGE).saturating_sub(1)..seen.end.div_ceil(PAGE) + 1;
        let mut missing = Vec::new();
        for page in near {
            let rows = page * PAGE..((page + 1) * PAGE).min(known);
            if rows.is_empty() {
                break;
            }
            let there = self.all.entry(page).or_default();
            if there.until < rows.end {
                there.until = rows.end;
                #[cfg(any(test, feature = "diagnose"))]
                {
                    there.is_waited_for = true;
                }
                missing.push(Missing { page, rows, state: self.state });
            }
        }
        missing
    }

    pub fn put(&mut self, missing: &Missing, rows: Vec<Row>, seen: &Range<u64>) {
        if missing.state != self.state {
            return;
        }
        let page = self.all.entry(missing.page).or_default();
        // One that was asked for later has more.
        if page.state != self.state || rows.len() >= page.rows.len() {
            (page.rows, page.state) = (rows.into(), self.state);
        }
        #[cfg(any(test, feature = "diagnose"))]
        {
            page.is_waited_for = missing.rows.end < page.until;
        }
        let middle = (seen.start + seen.end) / 2 / PAGE;
        let bytes = |all: &BTreeMap<u64, Page>| -> usize {
            all.values().flat_map(|page| page.rows.iter()).map(Row::bytes).sum()
        };
        while self.all.len() > MOST || (self.all.len() > 3 && bytes(&self.all) > BYTES) {
            let furthest = self.all.keys().copied().max_by_key(|page| page.abs_diff(middle));
            let Some(furthest) = furthest else { return };
            self.all.remove(&furthest);
        }
    }

    /// Nothing is waited for.
    #[cfg(any(test, feature = "diagnose"))]
    pub fn is_whole(&self) -> bool {
        !self.all.values().any(|page| page.is_waited_for)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_near_is_read_once_and_what_is_far_goes() {
        let mut pages = Pages::default();
        let missing = pages.missing(&(0..40), 1000);
        assert_eq!(missing.iter().map(|one| one.page).collect::<Vec<_>>(), [0, 1, 2]);
        assert_eq!(missing[1].rows, 32..64);
        assert!(pages.missing(&(0..40), 1000).is_empty() && !pages.is_whole());
        for one in &missing {
            pages.put(one, vec![Row::default(); 32], &(0..40));
        }
        assert!(pages.is_whole() && pages.row(95).is_some() && pages.row(96).is_none());
        for at in 10..100 {
            for one in pages.missing(&(at * PAGE..at * PAGE + 9), 10_000) {
                pages.put(&one, vec![Row::default(); 32], &(at * PAGE..at * PAGE + 9));
            }
        }
        assert!(pages.row(0).is_none() && pages.row(99 * PAGE).is_some());
        assert_eq!(pages.all.len(), MOST);
    }

    #[test]
    fn a_page_the_table_grew_into_is_read_again() {
        let mut pages = Pages::default();
        let first = pages.missing(&(0..10), 5);
        assert_eq!(first[0].rows, 0..5);
        pages.put(&first[0], vec![Row::default(); 5], &(0..10));
        assert!(pages.missing(&(0..10), 5).is_empty());
        let more = pages.missing(&(0..10), 9);
        assert_eq!(more[0].rows, 0..9);
        assert!(pages.row(4).is_some(), "what was there stays meanwhile");
        // Of another table by now.
        pages.forget();
        pages.put(&more[0], vec![Row::default(); 9], &(0..10));
        assert!(pages.row(4).is_some() && pages.row(5).is_none());
        let again = pages.missing(&(0..10), 9);
        // It couldn't be read, or there is less than there was.
        pages.put(&again[0], Vec::new(), &(0..10));
        assert!(pages.missing(&(0..10), 9).is_empty() && pages.is_whole());
        assert!(pages.row(0).is_none());
    }
}
