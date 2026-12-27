//! What can be folded, by the lines' indentation: a line with deeper ones
//! under it folds them. What is folded is the pane's to know (`folds.rs`).

use gpui_base::input::FoldRange;
use overterm_text::{Rope, position};

/// No fold is looked for past so many lines.
pub(crate) const FAR: usize = 200_000;
/// The most that are folded at once: the view looks through all of them for
/// each.
const MOST: usize = 4_000;
/// What a line begins is looked for past so many with nothing on them.
const BLANK: usize = 100;

#[derive(Clone, Copy)]
struct Indent {
    columns: usize,
    /// The line opens with a closing bracket.
    closes: bool,
}

/// None of a line with nothing on it: it belongs to what is around it.
fn indent(text: &Rope, line: usize, tab_width: usize) -> Option<Indent> {
    let start = position::line_start(text, line);
    let mut columns = 0;
    for byte in text.slice(start..).bytes() {
        match byte {
            b' ' => columns += 1,
            b'\t' => columns += tab_width - columns % tab_width,
            b'\n' | b'\r' => return None,
            byte => return Some(Indent { columns, closes: b"}])".contains(&byte) }),
        }
    }
    None
}

/// As the view hides it: what is between two lines that stay. `last` is the
/// block's last, and stays when it closes the block.
fn range(header: usize, last: usize, is_closed: bool) -> Option<FoldRange> {
    let end = if is_closed { last } else { last + 1 };
    (end > header + 1).then(|| FoldRange::new(header, end))
}

/// Whether a block begins with `line`.
pub(crate) fn is_first(text: &Rope, line: usize, tab_width: usize) -> bool {
    let Some(own) = indent(text, line, tab_width) else { return false };
    let after = line + 1..position::lines(text).min(line + 1 + BLANK);
    let next = after.into_iter().find_map(|line| indent(text, line, tab_width));
    next.is_some_and(|next| next.columns > own.columns)
}

/// The block whose first line is `header`.
pub(crate) fn block(text: &Rope, header: usize, tab_width: usize) -> Option<FoldRange> {
    let own = indent(text, header, tab_width)?;
    let lines = position::lines(text).min(header.saturating_add(FAR));
    let mut last = header;
    for line in header + 1..lines {
        let Some(next) = indent(text, line, tab_width) else { continue };
        if next.columns <= own.columns {
            let is_closed = next.closes && next.columns == own.columns && last > header;
            return range(header, if is_closed { line } else { last }, is_closed);
        }
        last = line;
    }
    range(header, last, false)
}

/// The block `line` begins, or else the nearest around it, of those that are
/// open.
pub(crate) fn around(
    text: &Rope,
    line: usize,
    tab_width: usize,
    is_open: impl Fn(usize) -> bool,
) -> Option<FoldRange> {
    // A line with nothing on it may be past the end of what is above it.
    let is_blank = indent(text, line, tab_width).is_none();
    let mut header = line;
    loop {
        if is_open(header)
            && let Some(block) = block(text, header, tab_width)
            && (!is_blank || line < block.end_line)
        {
            return Some(block);
        }
        header = above(text, header, tab_width)?;
    }
}

/// The first line of the block `line` is in, itself not being it.
fn above(text: &Rope, line: usize, tab_width: usize) -> Option<usize> {
    let far = line.saturating_sub(FAR);
    let mut lines = (far..=line).rev();
    let own = lines.by_ref().find_map(|line| indent(text, line, tab_width).map(|one| (line, one)));
    let (own_line, own) = own?;
    if own_line < line && block(text, own_line, tab_width).is_some_and(|one| one.end_line > line) {
        return Some(own_line);
    }
    lines.find(|&line| {
        indent(text, line, tab_width).is_some_and(|one| {
            one.columns < own.columns || (own.closes && one.columns == own.columns && !one.closes)
        })
    })
}

/// All of a text's, in its order.
pub(crate) fn all(text: &Rope, tab_width: usize) -> Vec<FoldRange> {
    struct Open {
        line: usize,
        columns: usize,
        last: usize,
    }
    let lines = position::lines(text);
    let mut found = Vec::new();
    let mut open: Vec<Open> = Vec::new();
    for line in 0..lines {
        let Some(Indent { columns, closes }) = indent(text, line, tab_width) else { continue };
        while let Some(one) = open.pop_if(|one| one.columns >= columns) {
            let is_closed = closes && one.columns == columns && one.last > one.line;
            let last = if is_closed { line } else { one.last };
            found.extend(range(one.line, last, is_closed));
            if let Some(around) = open.last_mut() {
                around.last = last;
            }
        }
        if let Some(around) = open.last_mut() {
            around.last = line;
        }
        open.push(Open { line, columns, last: line });
    }
    while let Some(one) = open.pop() {
        found.extend(range(one.line, one.last, false));
        if let Some(around) = open.last_mut() {
            around.last = one.last;
        }
    }
    found.sort_by_key(|one| one.start_line);
    found
}

/// How many are around each of `all`, itself counted.
pub(crate) fn depths(all: &[FoldRange]) -> Vec<usize> {
    let mut around: Vec<usize> = Vec::new();
    let depth = |one: &FoldRange| {
        while around.pop_if(|end| *end <= one.start_line).is_some() {}
        around.push(one.end_line);
        around.len()
    };
    all.iter().map(depth).collect()
}

/// As many as can be folded at once.
pub(crate) fn keep_most(folds: &mut Vec<FoldRange>) {
    if folds.len() > MOST {
        // Those in no other hide the same.
        let mut end = 0;
        folds.retain(|one| {
            let is_outer = one.start_line >= end;
            if is_outer {
                end = one.end_line;
            }
            is_outer
        });
        folds.truncate(MOST);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "\
fn a() {
    if b {
        c

        d
    }
}
def e:
    f

    g
h
i:
    j
    k";

    fn pairs(ranges: Vec<FoldRange>) -> Vec<(usize, usize)> {
        ranges.iter().map(|one| (one.start_line, one.end_line)).collect()
    }

    #[test]
    fn blocks_are_by_indentation() {
        let text = Rope::from_str(TEXT);
        assert_eq!(pairs(all(&text, 4)), [(0, 6), (1, 5), (7, 11), (12, 15)]);
        for one in all(&text, 4) {
            assert_eq!(block(&text, one.start_line, 4), Some(one));
        }
        for line in [2, 3, 4, 5, 6, 8, 11, 13] {
            assert_eq!(block(&text, line, 4), None, "{line}");
        }
        for line in 0..15 {
            assert_eq!(is_first(&text, line, 4), block(&text, line, 4).is_some(), "{line}");
        }
        assert_eq!(depths(&all(&text, 4)), [1, 2, 1, 1]);
        assert!(all(&Rope::new(), 4).is_empty());
        // One line under it is hidden as well; none isn't.
        assert_eq!(pairs(all(&Rope::from_str("a\n\tb\nc"), 4)), [(0, 2)]);
        assert_eq!(pairs(all(&Rope::from_str("a {\n}\n"), 4)), []);
        // What one ends with another may begin with.
        let both = all(&Rope::from_str("if a {\n  b\n} else {\n  c\n    d\n}\n"), 4);
        assert_eq!(depths(&both), [1, 1, 2]);
        assert_eq!(pairs(both), [(0, 2), (2, 5), (3, 5)]);
    }

    #[test]
    fn a_line_knows_its_block() {
        let text = Rope::from_str(TEXT);
        let expected =
            [None, Some(0), Some(1), Some(1), Some(1), Some(1), Some(0), None, Some(7), Some(7)];
        let found: Vec<_> = (0..10).map(|line| above(&text, line, 4)).collect();
        assert_eq!(found, expected);
    }

    #[test]
    fn many_are_the_outer_ones() {
        let text = "a\n  b\n    c\n  d\ne\n".repeat(MOST / 2 + 10);
        let mut found = all(&Rope::from_str(&text), 4);
        assert_eq!(found.len(), MOST + 20);
        keep_most(&mut found);
        assert_eq!(found.len(), MOST / 2 + 10);
        assert!(found.iter().all(|one| one.start_line % 5 == 0));
    }
}
