//! What can be folded: a line with deeper ones under it folds them, the first of
//! some lines of comments the others, `#region` all until its end, and a note's
//! heading what is under it. What is
//! folded is the pane's to know (`folds.rs`).

use std::ops::{ControlFlow, Range};
use std::rc::Rc;

use gpui_base::input::FoldRange;
use overterm_text::{Rope, position};

use crate::signs::{Head, Kind, Signs};

/// No fold is looked for past so many lines.
pub(crate) const FAR: usize = 200_000;
/// The most that are folded at once: the view looks through all of them for
/// each.
const MOST: usize = 4_000;
/// What a line begins is looked for past so many with nothing on them.
const BLANK: usize = 100;
/// A comment that opens isn't followed further, should it have no end.
const COMMENT: usize = 5_000;
/// So many lines are looked at for the ends of all regions on the screen.
const REGIONS: usize = 50_000;

/// What a line begins.
struct Block {
    range: FoldRange,
    /// Its last line closes it, and stays.
    is_closed: bool,
}

impl Block {
    /// As the view hides it: what is between two lines that stay.
    fn new(header: usize, last: usize, is_closed: bool) -> Option<Self> {
        let end = if is_closed { last } else { last + 1 };
        (end > header + 1).then(|| Self { range: FoldRange::new(header, end), is_closed })
    }

    fn has(&self, line: usize) -> bool {
        line < self.range.end_line || (self.is_closed && line == self.range.end_line)
    }
}

/// Whether `other` is content of a line that is `columns` in, or ends it. A
/// comment that isn't deeper is neither: some are written from the first column
/// on, wherever they are.
fn is_deeper(other: &Head, columns: usize) -> Option<bool> {
    let is_deeper = other.columns > columns;
    (is_deeper || matches!(other.kind, Kind::Code | Kind::Opens)).then_some(is_deeper)
}

/// Whether a region `columns` in can't go on over `other`.
fn ends_region(other: &Head, columns: usize) -> bool {
    other.columns < columns && other.kind != Kind::Comment
}

/// Of a note, in its order: a heading's line, and the one after the last under
/// it.
pub(crate) type Sections = Rc<[(usize, usize)]>;

/// A text's lines, for whoever looks for what can be folded.
pub(crate) struct Lines<'a> {
    pub text: &'a Rope,
    pub tab_width: usize,
    pub signs: Signs,
    pub sections: Sections,
}

impl Lines<'_> {
    fn section(&self, header: usize) -> Option<Block> {
        let at = self.sections.binary_search_by_key(&header, |it| it.0).ok()?;
        Block::new(header, self.sections[at].1 - 1, false)
    }

    /// The nearest open one that `line` is under.
    fn section_over(&self, line: usize, is_open: &impl Fn(usize) -> bool) -> Option<FoldRange> {
        let before = self.sections.partition_point(|it| it.0 < line);
        let mut over = self.sections[..before].iter().rev().filter(|it| line < it.1);
        over.find_map(|it| self.section(it.0).filter(|_| is_open(it.0))).map(|it| it.range)
    }

    fn head(&self, line: usize) -> Option<Head> {
        self.signs.head(self.text, line, self.tab_width)
    }

    /// Whether `line` is a comment `columns` in.
    fn is_comment(&self, line: usize, columns: usize) -> bool {
        self.head(line).is_some_and(|it| it.kind == Kind::Comment && it.columns == columns)
    }

    fn is_after_comment(&self, line: usize, columns: usize) -> bool {
        line.checked_sub(1).is_some_and(|before| self.is_comment(before, columns))
    }

    fn after(&self, line: usize, most: usize) -> Range<usize> {
        line + 1..position::lines(self.text).min(line.saturating_add(most))
    }

    /// Which of `lines` begin something.
    pub fn first_ones(&self, lines: &[usize]) -> Vec<usize> {
        let mut left = REGIONS;
        lines.iter().copied().filter(|line| self.is_first(*line, &mut left)).collect()
    }

    fn is_first(&self, line: usize, left: &mut usize) -> bool {
        if self.section(line).is_some() {
            return true;
        }
        let Some(own) = self.head(line) else { return false };
        match own.kind {
            Kind::RegionEnd => false,
            Kind::Comment => {
                !self.is_after_comment(line, own.columns) && self.is_comment(line + 1, own.columns)
            }
            // One whose end is too far to look for now may have one.
            Kind::Region => self.region_end(line, own.columns, left).is_some() || *left == 0,
            Kind::Opens if self.comment_end(line, own.columns).is_some() => true,
            Kind::Opens | Kind::Code => {
                let mut after = self.after(line, 1 + BLANK).filter_map(|line| self.head(line));
                after.find_map(|next| is_deeper(&next, own.columns)) == Some(true)
            }
        }
    }

    /// What `header` begins.
    pub fn block(&self, header: usize) -> Option<FoldRange> {
        self.begun_by(header).map(|block| block.range)
    }

    fn begun_by(&self, header: usize) -> Option<Block> {
        if let Some(section) = self.section(header) {
            return Some(section);
        }
        let own = self.head(header)?;
        let by_mark = |last| Block::new(header, last, false);
        match own.kind {
            Kind::RegionEnd => None,
            Kind::Comment if self.is_after_comment(header, own.columns) => None,
            Kind::Comment => {
                let others = self.after(header, FAR);
                let others = others.take_while(|line| self.is_comment(*line, own.columns));
                by_mark(header + others.count())
            }
            Kind::Region => {
                self.region_end(header, own.columns, &mut { usize::MAX }).and_then(by_mark)
            }
            Kind::Opens | Kind::Code => {
                let is_comment = own.kind == Kind::Opens;
                let end = is_comment.then(|| self.comment_end(header, own.columns)).flatten();
                end.map_or_else(|| self.deeper_than(header, own.columns), by_mark)
            }
        }
    }

    /// The lines under `header` that are more than `columns` in.
    fn deeper_than(&self, header: usize, columns: usize) -> Option<Block> {
        let mut last = header;
        for line in self.after(header, FAR) {
            let Some(next) = self.head(line) else { continue };
            match is_deeper(&next, columns) {
                Some(true) => last = line,
                Some(false) => {
                    let is_closed = next.closes && next.columns == columns && last > header;
                    return Block::new(header, if is_closed { line } else { last }, is_closed);
                }
                None => {}
            }
        }
        Block::new(header, last, false)
    }

    /// Where the region ends that begins with `header`: at an end as far in as
    /// it is, past others that are, and before anything that is less far in. So
    /// it is within one block or has whole ones in it. `left`: so many lines may
    /// be looked at.
    fn region_end(&self, header: usize, columns: usize, left: &mut usize) -> Option<usize> {
        let mut open = 1;
        for line in self.after(header, FAR) {
            *left = left.checked_sub(1)?;
            let Some(next) = self.head(line) else { continue };
            if ends_region(&next, columns) {
                return None;
            }
            open = match next.kind {
                Kind::Region if next.columns == columns => open + 1,
                Kind::RegionEnd if next.columns == columns => open - 1,
                _ => open,
            };
            if open == 0 {
                return Some(line);
            }
        }
        None
    }

    /// Where the comment ends that `header` opens, before anything that is less
    /// far in.
    fn comment_end(&self, header: usize, columns: usize) -> Option<usize> {
        let ends = self.after(header, COMMENT).try_for_each(|line| match self.head(line) {
            Some(next) if next.columns < columns => ControlFlow::Break(None),
            Some(_) if self.signs.is_closed_at(self.text, line) => ControlFlow::Break(Some(line)),
            _ => ControlFlow::Continue(()),
        });
        ends.break_value().flatten()
    }

    /// What `line` begins, or else the nearest it is in, of those that are open.
    pub fn around(&self, line: usize, is_open: impl Fn(usize) -> bool) -> Option<FoldRange> {
        let own = self.head(line);
        // The first of the comments that `line` is one of.
        let comments = own.filter(|own| own.kind == Kind::Comment).and_then(|own| {
            let before = (line.saturating_sub(FAR)..line).rev();
            before.take_while(|line| self.is_comment(*line, own.columns)).last()
        });
        for header in [Some(line), comments].into_iter().flatten() {
            if is_open(header)
                && let Some(range) = self.block(header)
            {
                return Some(range);
            }
        }
        let section = self.section_over(line, &is_open);
        // Where the search ends: what is around it begins before.
        let first = section.as_ref().map_or(0, |it| it.start_line + 1);
        // How far in the last code is that was seen. None of a comment nor of a
        // line with nothing on it: they are in what is around them.
        let mut inner = own.filter(|own| own.kind == Kind::Code);
        // How far in the regions are that have no end: those over them have none.
        let mut without_end = Vec::new();
        for header in (line.saturating_sub(FAR).max(first)..line).rev() {
            let Some(own) = self.head(header) else { continue };
            let may_be = match own.kind {
                Kind::Comment | Kind::RegionEnd => false,
                Kind::Region => !without_end.contains(&own.columns),
                Kind::Opens => true,
                Kind::Code => inner.is_none_or(|inner| {
                    own.columns < inner.columns || (inner.closes && own.columns == inner.columns)
                }),
            };
            if !may_be {
                continue;
            }
            if own.kind == Kind::Code {
                inner = Some(own);
            }
            match self.begun_by(header) {
                Some(block) if is_open(header) && block.has(line) => return Some(block.range),
                None if own.kind == Kind::Region => without_end.push(own.columns),
                _ => {}
            }
        }
        section
    }

    /// All of the text's, in its order, no two with one first line. It goes
    /// through the lines once.
    pub fn all(&self) -> Vec<FoldRange> {
        struct Open {
            line: usize,
            columns: usize,
            last: usize,
        }
        let lines = position::lines(self.text);
        // And whether a mark begins it, which goes before.
        let mut found: Vec<(FoldRange, bool)> = Vec::new();
        let mut add = |first, last, is_closed, by_mark| {
            found.extend(Block::new(first, last, is_closed).map(|block| (block.range, by_mark)));
        };
        let mut open: Vec<Open> = Vec::new();
        // First lines, and how far in they are.
        let mut regions: Vec<(usize, usize)> = Vec::new();
        let (mut comment, mut comments) = (None::<(usize, usize)>, None::<(usize, usize)>);
        for line in 0..lines {
            let head = self.head(line);
            let of = head.filter(|it| it.kind == Kind::Comment).map(|it| it.columns);
            if comments.map(|(_, columns)| columns) != of {
                if let Some((first, _)) = comments {
                    add(first, line - 1, false, true);
                }
                comments = of.map(|columns| (line, columns));
            }
            let Some(head) = head else { continue };
            let Head { columns, closes, kind } = head;

            if let Some((first, of)) = comment {
                let is_closed = columns >= of && self.signs.is_closed_at(self.text, line);
                if is_closed && line - first < COMMENT {
                    add(first, line, false, true);
                }
                if is_closed || columns < of {
                    comment = None;
                }
            }
            if kind == Kind::Opens && comment.is_none() {
                comment = Some((line, columns));
            }

            while regions.pop_if(|(_, of)| ends_region(&head, *of)).is_some() {}
            if kind == Kind::Region {
                regions.push((line, columns));
            } else if kind == Kind::RegionEnd
                && let Some((first, _)) = regions.pop_if(|(_, of)| *of == columns)
            {
                add(first, line, false, true);
            }

            if is_deeper(&head, columns).is_none() {
                // In what is less far in, and the end of nothing.
                if let Some(around) = open.iter_mut().rev().find(|one| one.columns < columns) {
                    around.last = line;
                }
                continue;
            }
            while let Some(one) = open.pop_if(|one| one.columns >= columns) {
                let is_closed = closes && one.columns == columns && one.last > one.line;
                let last = if is_closed { line } else { one.last };
                add(one.line, last, is_closed, false);
                if let Some(around) = open.last_mut() {
                    around.last = around.last.max(last);
                }
            }
            if let Some(around) = open.last_mut() {
                around.last = line;
            }
            open.push(Open { line, columns, last: line });
        }
        if let Some((first, _)) = comments {
            add(first, lines - 1, false, true);
        }
        while let Some(one) = open.pop() {
            add(one.line, one.last, false, false);
            if let Some(around) = open.last_mut() {
                around.last = around.last.max(one.last);
            }
        }
        let sections = self.sections.iter().filter_map(|it| self.section(it.0));
        found.retain(|(one, _)| self.section(one.start_line).is_none());
        found.extend(sections.map(|it| (it.range, true)));
        found.sort_by_key(|(one, by_mark)| (one.start_line, !by_mark));
        found.dedup_by_key(|(one, _)| one.start_line);
        found.into_iter().map(|(one, _)| one).collect()
    }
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
    use overterm_syntax::Language;
    use proptest::prelude::*;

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

    fn of<'a>(text: &'a Rope, language: Option<&str>) -> Lines<'a> {
        let language = language.map(|id| Language::named(id).unwrap());
        Lines { text, tab_width: 4, signs: Signs::of(language), sections: Rc::default() }
    }

    fn pair(one: FoldRange) -> (usize, usize) {
        (one.start_line, one.end_line)
    }

    fn all(text: &str, language: Option<&str>) -> Vec<(usize, usize)> {
        let text = Rope::from_str(text);
        of(&text, language).all().into_iter().map(pair).collect()
    }

    /// What is around each line.
    fn around(text: &str, language: Option<&str>) -> Vec<Option<(usize, usize)>> {
        let text = Rope::from_str(text);
        let lines = of(&text, language);
        (0..position::lines(&text)).map(|line| lines.around(line, |_| true).map(pair)).collect()
    }

    #[test]
    fn a_heading_has_what_is_under_it() {
        let text = Rope::from_str("so\n# A\na\n- b\n  c\n## B\nd\n\n# C\n# D\ne");
        let mut lines = of(&text, None);
        lines.sections = [(1, 8), (5, 8), (8, 9), (9, 11)].into();
        let all: Vec<_> = lines.all().into_iter().map(pair).collect();
        assert_eq!(all, [(1, 8), (3, 5), (5, 8), (9, 11)]);
        assert_eq!(depths(&lines.all()), [1, 2, 2, 1]);
        assert_eq!(lines.first_ones(&(0..11).collect::<Vec<_>>()), [1, 3, 5, 9]);
        let around = |line| lines.around(line, |_| true).map(pair);
        let found: Vec<_> = (0..11).map(around).collect();
        let [a, b, c, d] = [(1, 8), (3, 5), (5, 8), (9, 11)].map(Some);
        assert_eq!(found, [None, a, a, b, b, c, c, c, None, d, d]);
        // Of a folded one what is around it is next.
        assert_eq!(lines.around(6, |line| line != 5).map(pair), a);
    }

    #[test]
    fn blocks_are_by_indentation() {
        assert_eq!(all(TEXT, None), [(0, 6), (1, 5), (7, 11), (12, 15)]);
        let text = Rope::from_str(TEXT);
        assert_eq!(depths(&of(&text, None).all()), [1, 2, 1, 1]);
        assert_eq!(all("", None), []);
        // One line under it is hidden as well; none isn't.
        assert_eq!(all("a\n\tb\nc", None), [(0, 2)]);
        assert_eq!(all("a {\n}\n", None), []);
        // What one ends with another may begin with.
        let both = "if a {\n  b\n} else {\n  c\n    d\n}\n";
        assert_eq!(all(both, None), [(0, 2), (2, 5), (3, 5)]);
        assert_eq!(depths(&of(&Rope::from_str(both), None).all()), [1, 1, 2]);
    }

    #[test]
    fn a_line_knows_its_block() {
        let [a, b, e, i] = [Some((0, 6)), Some((1, 5)), Some((7, 11)), Some((12, 15))];
        let expected = [a, b, b, b, b, b, a, e, e, e, e, None, i, i, i];
        assert_eq!(around(TEXT, None), expected);
        // The last bracket is of what is before it.
        let text = "if a {\n  b\n} else {\n  c\n}\n";
        assert_eq!(around(text, None)[4], Some((2, 4)));
        // What is folded already isn't it, nor is one that ends before.
        let text = Rope::from_str("a\n  b {\n    c\n  }\nd\n");
        let lines = of(&text, None);
        assert_eq!(lines.around(3, |line| line != 1).map(pair), Some((0, 4)));
        assert_eq!(lines.around(4, |_| true), None);
    }

    #[test]
    fn comments_fold_to_their_first_line() {
        let text = "\
// one
// two
// three
fn a() {
    // four
    //five

    // six
    b(); // not one
    // seven
}

// eight
";
        assert_eq!(all(text, Some("rust")), [(0, 3), (3, 10), (4, 6)]);
        // In no language they are lines like any other.
        assert_eq!(all(text, None), [(3, 10)]);
        let [one, a, four] = [Some((0, 3)), Some((3, 10)), Some((4, 6))];
        let expected = [one, one, one, a, four, four, a, a, a, a, a, None, None, None];
        assert_eq!(around(text, Some("rust")), expected);
    }

    /// As an editor writes it that puts its signs in the first column.
    #[test]
    fn a_comment_ends_no_block() {
        let text = "fn a() {\n    b\n//  c\n//  d\n    e\n}\n// f\ng\n";
        assert_eq!(all(text, Some("rust")), [(0, 5), (2, 4)]);
        assert_eq!(around(text, Some("rust"))[4], Some((0, 5)));
        // It is in what it is deeper than, and not in what it isn't.
        let text = "def a:\n    b\n    # c\n# d\ne\n";
        assert_eq!(all(text, Some("python")), [(0, 3)]);
        assert_eq!(around(text, Some("python"))[2..4], [Some((0, 3)), None]);
    }

    #[test]
    fn a_comment_that_opens_folds_to_its_end() {
        let text = "/*\none\n  two\n*/\na\n  /** b\n   * c\n   */\n  d\n/* e */\n/* f\ng\n";
        let expected = [(0, 4), (1, 3), (4, 9), (5, 8)];
        assert_eq!(all(text, Some("c")), expected);
        // One that isn't closed, or with something less far in, is none.
        assert_eq!(all("  /*\na\n*/\n/*\nb\n", Some("css")), []);
        assert_eq!(all("<!--\n#region\na\n-->\nb\n", Some("html")), [(0, 4)]);
    }

    #[test]
    fn regions_are_from_mark_to_mark() {
        let text = "\
//#region one
a {
  // #region two
  b
  // #endregion
}
//#region three
c
//#endregion
//#endregion one
//#region four
";
        let expected = [(0, 10), (1, 5), (2, 5), (6, 9)];
        assert_eq!(all(text, Some("typescript")), expected);
        let found = around(text, Some("typescript"));
        assert_eq!(found[3], Some((2, 5)));
        assert_eq!(found[7..], [Some((6, 9)), Some((6, 9)), Some((0, 10)), None, None]);
        // C#'s, which has no language here.
        let text = "class A {\n  #region b\n  c\n\n  d\n  #endregion\n}\n";
        assert_eq!(all(text, None), [(0, 6), (1, 6)]);
        // C's are in the first column, wherever they are, and end no block.
        let text = "void a() {\n  b;\n#pragma region c\n  d;\n#pragma endregion\n  e;\n}\n";
        assert_eq!(all(text, Some("c")), [(0, 6), (2, 5)]);
        // Out of what it is in there is no end for it.
        let text = "a {\n  //#region b\n  c\n}\nd {\n  //#endregion\n}\n";
        assert_eq!(all(text, Some("rust")), [(0, 3), (4, 6)]);
    }

    #[test]
    fn many_are_the_outer_ones() {
        let text = Rope::from_str(&"a\n  b\n    c\n  d\ne\n".repeat(MOST / 2 + 10));
        let mut found = of(&text, None).all();
        assert_eq!(found.len(), MOST + 20);
        keep_most(&mut found);
        assert_eq!(found.len(), MOST / 2 + 10);
        assert!(found.iter().all(|one| one.start_line % 5 == 0));
    }

    proptest! {
        /// All of them at once are those of the lines one by one, the arrow says
        /// so, and the nearest around a line is the last that has it.
        #[test]
        fn each_way_to_look_finds_the_same(
            lines in proptest::collection::vec(
                (0_usize..4, prop::sample::select(vec![
                    "", "a", "a", "b {", "}", "} c {", "// d", "// d", "//#region", "//#endregion",
                    "/* e */",
                ])),
                0..24,
            ),
        ) {
            let lines: Vec<_> =
                lines.iter().map(|(depth, line)| format!("{}{line}", "  ".repeat(*depth))).collect();
            let text = Rope::from_str(&lines.join("\n"));
            let text = of(&text, Some("rust"));
            let count = lines.len().max(1);
            let one_by_one: Vec<_> = (0..count).filter_map(|line| text.block(line)).collect();
            prop_assert_eq!(&text.all(), &one_by_one);
            let first: Vec<_> = one_by_one.iter().map(|one| one.start_line).collect();
            prop_assert_eq!(text.first_ones(&(0..count).collect::<Vec<_>>()), first);
            for line in 0..count {
                let blocks = (0..=line).rev().filter_map(|header| text.begun_by(header));
                let nearest = { blocks }.find(|block| block.has(line)).map(|block| block.range);
                prop_assert_eq!(text.around(line, |_| true), nearest, "line {}", line);
            }
        }
    }
}
