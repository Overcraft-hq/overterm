//! A unified diff of two texts by line, as the changes pane writes one
//! (Swift's `LineDiff.unified`): what comparing two responses of a request
//! shows ([`crate::history::difference`]).
//!
//! Myers' diff over line hashes, in linear space (the middle-snake
//! recursion, as diff-match-patch's bisect writes it), after trimming what
//! the two share at either end; past [`MAX_EDIT_DISTANCE`] a stretch is one
//! change whole. Lines are compared by a 64-bit FNV-1a hash of their bytes,
//! a `\r` before the newline included. The stretches come out as Swift's
//! do, the same choices made where two diffs are equally short, so the hunks
//! are the same.
//!
//! Only what the history needs; `overterm-text`'s `changed` module is the
//! editor's gutter, which takes a line's `\r` as part of its end.

/// Past this many differences in a stretch, the stretch is one change whole:
/// Myers is O((N+M)·D), and a text rewritten wholesale has nothing finer
/// worth showing.
pub const MAX_EDIT_DISTANCE: usize = 5000;

/// A unified diff and how many lines each way.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Unified {
    /// Empty when the two are the same.
    pub text: String,
    pub added: usize,
    pub removed: usize,
}

/// Laid over a last line's hash when it has no newline.
const UNTERMINATED: u64 = 0x9e37_79b9_7f4a_7c15;

/// A unified diff of the two texts with `context` lines around each change
/// and its `---`/`+++` headers. A last line with no newline is diff's:
/// unlike the same line with one, and marked `\ No newline at end of file`.
pub fn unified(before: &str, after: &str, from: &str, to: &str, context: usize) -> Unified {
    let old = lines(before);
    let new = lines(after);
    let old_open = !before.is_empty() && !before.ends_with('\n');
    let new_open = !after.is_empty() && !after.ends_with('\n');
    let mut a = line_hashes(before);
    let mut b = line_hashes(after);
    if old_open && let Some(last) = a.last_mut() {
        *last ^= UNTERMINATED;
    }
    if new_open && let Some(last) = b.last_mut() {
        *last ^= UNTERMINATED;
    }
    let mut differ = Differ { a: &a, b: &b, blocks: Vec::new() };
    differ.diff(0, a.len(), 0, b.len());
    let blocks = differ.blocks;
    if blocks.is_empty() {
        return Unified::default();
    }
    const NO_NEWLINE: &str = "\\ No newline at end of file";
    let mut out = vec![format!("--- {from}"), format!("+++ {to}")];
    // An old line as context or removed; a new one added — each its marker after it.
    let old_line = |out: &mut Vec<String>, prefix: char, index: usize| {
        out.push(format!("{prefix}{}", old[index]));
        if old_open && index == old.len() - 1 {
            out.push(NO_NEWLINE.to_owned());
        }
    };
    let new_line = |out: &mut Vec<String>, index: usize| {
        out.push(format!("+{}", new[index]));
        if new_open && index == new.len() - 1 {
            out.push(NO_NEWLINE.to_owned());
        }
    };
    // Blocks whose context touches join one hunk.
    let mut groups: Vec<Vec<Block>> = Vec::new();
    for block in blocks {
        match groups.last_mut() {
            Some(group)
                if group.last().is_some_and(|last| block.a_low - last.a_high <= 2 * context) =>
            {
                group.push(block);
            }
            _ => groups.push(vec![block]),
        }
    }
    let (mut added, mut removed) = (0, 0);
    for group in &groups {
        let (Some(first), Some(last)) = (group.first(), group.last()) else { continue };
        let a_start = first.a_low.saturating_sub(context);
        let b_start = first.b_low.saturating_sub(context);
        let a_end = old.len().min(last.a_high + context);
        let b_end = new.len().min(last.b_high + context);
        // An empty range is placed at the line before it (`-0,0` for an empty side).
        let a_from = if a_end > a_start { a_start + 1 } else { a_start };
        let b_from = if b_end > b_start { b_start + 1 } else { b_start };
        out.push(format!("@@ -{a_from},{} +{b_from},{} @@", a_end - a_start, b_end - b_start));
        let mut line = a_start;
        for block in group {
            while line < block.a_low {
                old_line(&mut out, ' ', line);
                line += 1;
            }
            for index in block.a_low..block.a_high {
                old_line(&mut out, '-', index);
            }
            for index in block.b_low..block.b_high {
                new_line(&mut out, index);
            }
            removed += block.a_high - block.a_low;
            added += block.b_high - block.b_low;
            line = block.a_high;
        }
        while line < a_end {
            old_line(&mut out, ' ', line);
            line += 1;
        }
    }
    Unified { text: out.join("\n") + "\n", added, removed }
}

/// The text's lines: split at every `\n` (a `\r` before one stays on its
/// line), a last newline ending the last line rather than starting an empty
/// one.
pub fn lines(text: &str) -> Vec<&str> {
    let mut parts: Vec<&str> = text.split('\n').collect();
    if parts.last() == Some(&"") {
        parts.pop();
    }
    parts
}

/// FNV-1a of each line's bytes, its newline left out; a trailing newline
/// ends the last line rather than starting an empty one.
fn line_hashes(text: &str) -> Vec<u64> {
    const START: u64 = 0xcbf2_9ce4_8422_2325;
    let mut hashes = Vec::with_capacity(text.len() / 32);
    let (mut hash, mut empty) = (START, true);
    for byte in text.bytes() {
        if byte == b'\n' {
            hashes.push(hash);
            (hash, empty) = (START, true);
        } else {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3);
            empty = false;
        }
    }
    if !empty {
        hashes.push(hash);
    }
    hashes
}

/// A changed stretch: lines `a_low..a_high` of the old text became
/// `b_low..b_high` of the new.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Block {
    a_low: usize,
    a_high: usize,
    b_low: usize,
    b_high: usize,
}

struct Differ<'a> {
    a: &'a [u64],
    b: &'a [u64],
    blocks: Vec<Block>,
}

impl Differ<'_> {
    /// Stretches are found in order: one that starts where the last ended
    /// joins it (a replacement split by the recursion is one hunk).
    fn emit(&mut self, block: Block) {
        match self.blocks.last_mut() {
            Some(last) if last.a_high == block.a_low && last.b_high == block.b_low => {
                last.a_high = block.a_high;
                last.b_high = block.b_high;
            }
            _ => self.blocks.push(block),
        }
    }

    fn diff(&mut self, mut a_low: usize, mut a_high: usize, mut b_low: usize, mut b_high: usize) {
        while a_low < a_high && b_low < b_high && self.a[a_low] == self.b[b_low] {
            a_low += 1;
            b_low += 1;
        }
        while a_low < a_high && b_low < b_high && self.a[a_high - 1] == self.b[b_high - 1] {
            a_high -= 1;
            b_high -= 1;
        }
        if a_low == a_high && b_low == b_high {
            return;
        }
        let block = Block { a_low, a_high, b_low, b_high };
        if a_low == a_high || b_low == b_high {
            return self.emit(block);
        }
        match self.middle_snake(a_low, a_high, b_low, b_high) {
            Some((x, y)) => {
                self.diff(a_low, x, b_low, y);
                self.diff(x, a_high, y, b_high);
            }
            None => self.emit(block),
        }
    }

    /// Where the forward and backward searches meet (Myers 1986, §4b, as
    /// diff-match-patch's bisect writes it), as a split point in the old and
    /// the new text; None past [`MAX_EDIT_DISTANCE`] or with nothing in
    /// common. Both ends differ: the caller trimmed what they share.
    fn middle_snake(
        &self,
        a_low: usize,
        a_high: usize,
        b_low: usize,
        b_high: usize,
    ) -> Option<(usize, usize)> {
        let (a, b) = (self.a, self.b);
        let n = (a_high - a_low).cast_signed();
        let m = (b_high - b_low).cast_signed();
        let max_d = ((n + m + 1) / 2).min((MAX_EDIT_DISTANCE / 2).cast_signed());
        let offset = max_d + 1;
        let size = 2 * max_d + 3;
        let mut forward = vec![-1_isize; size.cast_unsigned()];
        let mut backward = vec![-1_isize; size.cast_unsigned()];
        let at = |index: isize| index.cast_unsigned();
        forward[at(offset + 1)] = 0;
        backward[at(offset + 1)] = 0;
        let delta = n - m;
        // With an odd delta the paths meet on a forward step, else a backward one.
        let front = delta % 2 != 0;
        let (mut k1_start, mut k1_end, mut k2_start, mut k2_end) = (0, 0, 0, 0);
        let old = |x: isize| a[at(a_low.cast_signed() + x)];
        let new = |y: isize| b[at(b_low.cast_signed() + y)];
        let old_back = |x: isize| a[at(a_high.cast_signed() - 1 - x)];
        let new_back = |y: isize| b[at(b_high.cast_signed() - 1 - y)];
        for d in 0..max_d {
            let mut k1 = -d + k1_start;
            while k1 <= d - k1_end {
                let i = offset + k1;
                let mut x1 = if k1 == -d || (k1 != d && forward[at(i - 1)] < forward[at(i + 1)]) {
                    forward[at(i + 1)]
                } else {
                    forward[at(i - 1)] + 1
                };
                let mut y1 = x1 - k1;
                while x1 < n && y1 < m && old(x1) == new(y1) {
                    x1 += 1;
                    y1 += 1;
                }
                forward[at(i)] = x1;
                if x1 > n {
                    k1_end += 2;
                } else if y1 > m {
                    k1_start += 2;
                } else if front {
                    let j = offset + delta - k1;
                    if j >= 0 && j < size && backward[at(j)] != -1 && x1 >= n - backward[at(j)] {
                        return Some((
                            (a_low.cast_signed() + x1).cast_unsigned(),
                            (b_low.cast_signed() + y1).cast_unsigned(),
                        ));
                    }
                }
                k1 += 2;
            }
            let mut k2 = -d + k2_start;
            while k2 <= d - k2_end {
                let i = offset + k2;
                let mut x2 = if k2 == -d || (k2 != d && backward[at(i - 1)] < backward[at(i + 1)]) {
                    backward[at(i + 1)]
                } else {
                    backward[at(i - 1)] + 1
                };
                let mut y2 = x2 - k2;
                while x2 < n && y2 < m && old_back(x2) == new_back(y2) {
                    x2 += 1;
                    y2 += 1;
                }
                backward[at(i)] = x2;
                if x2 > n {
                    k2_end += 2;
                } else if y2 > m {
                    k2_start += 2;
                } else if !front {
                    let j = offset + delta - k2;
                    if j >= 0 && j < size && forward[at(j)] != -1 {
                        let x1 = forward[at(j)];
                        let y1 = offset + x1 - j;
                        if x1 >= n - x2 {
                            return Some((
                                (a_low.cast_signed() + x1).cast_unsigned(),
                                (b_low.cast_signed() + y1).cast_unsigned(),
                            ));
                        }
                    }
                }
                k2 += 2;
            }
        }
        None
    }
}
