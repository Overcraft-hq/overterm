//! Which rows a person has chosen: a few, or all of a hundred million.

use std::ops::Range;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Chosen {
    /// In order, none touching another.
    ranges: Vec<Range<u64>>,
    /// Where choosing began, and where it is.
    anchor: Option<u64>,
    lead: Option<u64>,
}

impl Chosen {
    pub fn ranges(&self) -> &[Range<u64>] {
        &self.ranges
    }

    pub fn count(&self) -> u64 {
        self.ranges.iter().map(|range| range.end - range.start).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.ranges.is_empty()
    }

    pub fn contains(&self, row: u64) -> bool {
        let after = self.ranges.partition_point(|range| range.start <= row);
        self.ranges[..after].last().is_some_and(|range| row < range.end)
    }

    /// The row the keys go from.
    pub fn lead(&self) -> Option<u64> {
        self.lead
    }

    pub fn only(&mut self, row: u64) {
        let range = row..row + 1;
        (self.ranges, self.anchor, self.lead) = (vec![range], Some(row), Some(row));
    }

    /// From where choosing began to here.
    pub fn until(&mut self, row: u64) {
        let anchor = *self.anchor.get_or_insert(row);
        let range = anchor.min(row)..anchor.max(row) + 1;
        (self.ranges, self.lead) = (vec![range], Some(row));
    }

    /// One more, or one less.
    pub fn turn(&mut self, row: u64) {
        let next = self.ranges.partition_point(|range| range.end <= row);
        match self.ranges.get(next).cloned() {
            Some(range) if range.contains(&row) => {
                let parts = [range.start..row, row + 1..range.end];
                self.ranges.splice(next..=next, parts.into_iter().filter(|part| !part.is_empty()));
            }
            _ => {
                let joins_last = next > 0 && self.ranges[next - 1].end == row;
                let joins_next = self.ranges.get(next).is_some_and(|range| range.start == row + 1);
                let start = if joins_last { self.ranges[next - 1].start } else { row };
                let end = if joins_next { self.ranges[next].end } else { row + 1 };
                let old = next - usize::from(joins_last)..next + usize::from(joins_next);
                self.ranges.splice(old, std::iter::once(start..end));
            }
        }
        (self.anchor, self.lead) = (Some(row), Some(row));
    }

    pub fn all(&mut self, rows: u64) {
        self.ranges = Vec::from_iter((rows > 0).then_some(0..rows));
        self.anchor.get_or_insert(0);
        self.lead.get_or_insert(0);
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// There are only so many rows.
    pub fn hold(&mut self, rows: u64) {
        for range in &mut self.ranges {
            range.end = range.end.min(rows);
        }
        self.ranges.retain(|range| !range.is_empty());
        for row in [&mut self.anchor, &mut self.lead] {
            *row = row.filter(|row| *row < rows);
        }
    }
}

#[cfg(test)]
#[allow(clippy::single_range_in_vec_init, reason = "ranges are what is compared")]
mod tests {
    use super::*;

    #[test]
    fn rows_are_chosen_one_by_one_and_together() {
        let mut chosen = Chosen::default();
        chosen.only(5);
        chosen.until(8);
        assert_eq!((chosen.ranges(), chosen.count()), (&[5..9][..], 4));
        chosen.until(3);
        assert_eq!((chosen.ranges(), chosen.lead()), (&[3..6][..], Some(3)));
        for (row, after) in [
            (4, &[3..4, 5..6][..]),
            (4, &[3..6]),
            (7, &[3..6, 7..8]),
            (6, &[3..8]),
            (3, &[4..8]),
            (0, &[0..1, 4..8]),
            (0, &[4..8]),
            (7, &[4..7]),
        ] {
            chosen.turn(row);
            assert_eq!(chosen.ranges(), after, "{row}");
        }
        assert!(chosen.contains(4) && chosen.contains(6));
        assert!(!chosen.contains(3) && !chosen.contains(7));
        chosen.all(10);
        assert_eq!((chosen.ranges(), chosen.lead()), (&[0..10][..], Some(7)));
        chosen.hold(6);
        assert_eq!((chosen.ranges(), chosen.lead()), (&[0..6][..], None));
        chosen.until(2);
        assert_eq!(chosen.ranges(), [2..3]);
        chosen.all(0);
        assert!(chosen.is_empty());
    }
}
