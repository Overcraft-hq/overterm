//! Which lines of a text are other than they were, for the marks beside them.
//! Myers' shortest way from one to the other ("An O(ND) Difference Algorithm
//! and Its Variations", 1986, 4b: in little memory), after what both have at
//! either end: a few edits in a long text cost reading it and not much more.

use std::ops::Range;

use ropey::Rope;

use crate::find::Cancel;

/// Lines further apart than this are said to be others altogether: finding
/// the way takes the square of it, and shows nobody anything.
const MOST: usize = 5_000;

/// A text by its lines: enough to say which are others in another, and small
/// beside the text. What a line ends with is no part of it, nor is an empty
/// one after the last line ending. (Two lines that are taken for the same
/// cost a mark, once in 2^64.)
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Fingerprint(Vec<u64>);

/// `now` stands where `before` stood; both from 0, and one of them may be
/// empty. Lines that are gone were before the line `now` starts with, which
/// may be the one after the last.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangedLines {
    pub before: Range<usize>,
    pub now: Range<usize>,
}

impl Fingerprint {
    /// Reads all of `text`.
    pub fn of(text: &Rope) -> Self {
        // FNV-1a.
        const START: u64 = 0xcbf2_9ce4_8422_2325;
        let step = |hash: u64, byte: u8| (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3);
        let mut lines = Vec::with_capacity(text.len() / 32);
        let (mut hash, mut is_empty, mut after_return) = (START, true, false);
        for byte in text.chunks().flat_map(str::bytes) {
            if byte == b'\n' {
                lines.push(hash);
                (hash, is_empty, after_return) = (START, true, false);
                continue;
            }
            if std::mem::take(&mut after_return) {
                hash = step(hash, b'\r');
            }
            // It may belong to the line's end.
            after_return = byte == b'\r';
            if !after_return {
                hash = step(hash, byte);
            }
            is_empty = false;
        }
        if !is_empty {
            lines.push(if after_return { step(hash, b'\r') } else { hash });
        }
        Self(lines)
    }

    /// What is other in `now`, in order; None when cancelled.
    pub fn changed_in(&self, now: &Self, cancel: &Cancel) -> Option<Vec<ChangedLines>> {
        let mut comparison = Comparison { a: &self.0, b: &now.0, cancel, found: Vec::new() };
        comparison.compare(0..self.0.len(), 0..now.0.len())?;
        Some(comparison.found)
    }
}

struct Comparison<'a> {
    a: &'a [u64],
    b: &'a [u64],
    cancel: &'a Cancel,
    found: Vec<ChangedLines>,
}

impl Comparison<'_> {
    /// None when cancelled.
    fn compare(&mut self, mut a: Range<usize>, mut b: Range<usize>) -> Option<()> {
        while !a.is_empty() && !b.is_empty() && self.a[a.start] == self.b[b.start] {
            a.start += 1;
            b.start += 1;
        }
        while !a.is_empty() && !b.is_empty() && self.a[a.end - 1] == self.b[b.end - 1] {
            a.end -= 1;
            b.end -= 1;
        }
        let meeting = if a.is_empty() || b.is_empty() { None } else { self.middle(&a, &b)? };
        match meeting {
            // Each goes half the way: it doesn't get deep.
            Some((x, y)) => {
                self.compare(a.start..x, b.start..y)?;
                self.compare(x..a.end, y..b.end)?;
            }
            None if a.is_empty() && b.is_empty() => {}
            None => self.found(a, b),
        }
        Some(())
    }

    /// One that goes on where the last ended is a part of it.
    fn found(&mut self, before: Range<usize>, now: Range<usize>) {
        match self.found.last_mut() {
            Some(last) if last.before.end == before.start && last.now.end == now.start => {
                last.before.end = before.end;
                last.now.end = now.end;
            }
            _ => self.found.push(ChangedLines { before, now }),
        }
    }

    /// Where the ways from the start and from the end meet, both looked for a
    /// step at a time. Some(None) when they are too long, or have nothing in
    /// common; None when cancelled. Both ends are others: `compare` saw to it.
    fn middle(&self, a: &Range<usize>, b: &Range<usize>) -> Option<Option<(usize, usize)>> {
        let from_start = |x: usize, y: usize| self.a[a.start + x] == self.b[b.start + y];
        let from_end = |x: usize, y: usize| self.a[a.end - 1 - x] == self.b[b.end - 1 - y];
        let steps = (a.len() + b.len()).div_ceil(2).min(MOST / 2);
        let (mut forward, mut backward) =
            (Ways::new(a.len(), b.len(), steps), Ways::new(a.len(), b.len(), steps));
        let delta = a.len().cast_signed() - b.len().cast_signed();
        for step in 0..steps {
            if self.cancel.is_cancelled() {
                return None;
            }
            // Their difference decides which of the two makes the last step.
            let is_odd = delta % 2 != 0;
            let meets = |x: usize, diagonal: isize, other: &Ways| {
                other.at(delta - diagonal).is_some_and(|theirs| x + theirs >= a.len())
            };
            let met = forward
                .step(step, from_start, |x, diagonal| is_odd && meets(x, diagonal, &backward));
            if let Some((x, y)) = met {
                return Some(Some((a.start + x, b.start + y)));
            }
            let met = backward
                .step(step, from_end, |x, diagonal| !is_odd && meets(x, diagonal, &forward));
            if let Some((x, y)) = met {
                return Some(Some((a.end - x, b.end - y)));
            }
        }
        Some(None)
    }
}

/// How far one gets from an end with so many lines taken or put in, by the
/// diagonal one is on: how many more were taken than put in.
struct Ways {
    lengths: (usize, usize),
    /// Of each diagonal, from the lowest there can be; None where nobody was.
    furthest: Vec<Option<usize>>,
    middle: isize,
}

impl Ways {
    fn new(a: usize, b: usize, steps: usize) -> Self {
        let middle = steps.cast_signed() + 1;
        Self { lengths: (a, b), furthest: vec![None; 2 * steps + 3], middle }
    }

    fn at(&self, diagonal: isize) -> Option<usize> {
        let index = usize::try_from(diagonal + self.middle).ok()?;
        *self.furthest.get(index)?
    }

    /// Goes one further on every diagonal, and from there along what is the
    /// same; where `is_met` says so it is over.
    fn step(
        &mut self,
        step: usize,
        is_same: impl Fn(usize, usize) -> bool,
        is_met: impl Fn(usize, isize) -> bool,
    ) -> Option<(usize, usize)> {
        let (length_a, length_b) = self.lengths;
        let step = step.cast_signed();
        for diagonal in (-step..=step).step_by(2) {
            // Past either end there is no way.
            let place = |x: usize| {
                let y = usize::try_from(x.cast_signed() - diagonal).ok()?;
                (x <= length_a && y <= length_b).then_some((x, y))
            };
            let taken = self.at(diagonal - 1).and_then(|x| place(x + 1));
            let put_in = self.at(diagonal + 1).and_then(place);
            let place = if step == 0 { Some((0, 0)) } else { taken.max(put_in) };
            let index = usize::try_from(diagonal + self.middle).unwrap_or_default();
            let Some((mut x, mut y)) = place else {
                self.furthest[index] = None;
                continue;
            };
            while x < length_a && y < length_b && is_same(x, y) {
                x += 1;
                y += 1;
            }
            self.furthest[index] = Some(x);
            if is_met(x, diagonal) {
                return Some((x, y));
            }
        }
        None
    }
}
