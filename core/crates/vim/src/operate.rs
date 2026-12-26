//! What changes the text at one key: operators, `p`, `J`, `r`, `~`.

use overterm_text::{Change, LineEnding, MAX_BYTES};

use crate::command::{Command, Motion, Operator, Target};
use crate::memory::Register;
use crate::motion::{Reach, Span, exclusive};
use crate::object::object;
use crate::scan::Text;
use crate::{Do, Vim, Work};

/// A letter to one letter: one whose other case is two (ŉ) stays.
fn cased(char: char, operator: Operator) -> char {
    let to_upper = match operator {
        Operator::Upper => true,
        Operator::Lower => false,
        _ => !char.is_uppercase(),
    };
    match (char, to_upper) {
        ('ß', true) => return 'ẞ',
        ('İ', false) => return 'i',
        _ => {}
    }
    let one = |mut chars: Box<dyn Iterator<Item = char>>| {
        chars.next().filter(|_| chars.next().is_none()).unwrap_or(char)
    };
    if to_upper { one(Box::new(char.to_uppercase())) } else { one(Box::new(char.to_lowercase())) }
}

/// `text` with every line ended as this text ends them.
fn with_endings(text: &str, ending: &str) -> String {
    let text = text.replace("\r\n", "\n");
    if ending == "\n" { text } else { text.replace('\n', ending) }
}

impl Vim {
    pub(crate) fn operate(
        &mut self,
        operator: Operator,
        target: &Target,
        command: &Command,
        work: &mut Work,
    ) -> bool {
        let rope = work.rope.clone();
        let text = &Text::new(&rope);
        let at = work.at;
        let mut levels = 1;
        let mut is_visual = false;
        let (span, origin) = match target {
            Target::Lines => {
                let first = text.number(at);
                let Some(last) = text.down(first, command.times() - 1) else { return false };
                // Where the last line's text begins, when that is before the
                // cursor: Vim's `dd` is a motion to it.
                let landed = text.first_non_blank(text.numbered(last));
                let origin = if operator == Operator::Yank { at } else { at.min(landed) };
                (Span::Lines(first, last), origin)
            }
            Target::Motion(motion) => {
                let landing = self.land(motion, at, command.count, Some(operator), text, work.pane);
                let Some(landing) = landing else {
                    // `s` with no letter there begins to insert all the same.
                    let is_letter = matches!(motion, Motion::Left { .. } | Motion::Right { .. });
                    if operator == Operator::Change && is_letter {
                        work.origin(at);
                        self.insert_at(at, work);
                        return true;
                    }
                    return false;
                };
                if landing.is_jump {
                    self.jump_from(at, text);
                }
                let (start, end) = (at.min(landing.at), at.max(landing.at));
                // `y_` is `yy`.
                let stays = operator == Operator::Yank && *motion == Motion::ThisLine;
                let span = match landing.reach {
                    Reach::Before => exclusive(text, start, end),
                    Reach::UpTo => Span::Letters(start..end),
                    Reach::Onto => Span::Letters(start..text.after(end)),
                    Reach::Lines => Span::Lines(text.number(start), text.number(end)),
                };
                (span, if stays { at } else { start })
            }
            Target::Object(wanted) => {
                let Some(span) = object(*wanted, at, command.times(), text) else { return false };
                let origin = match &span {
                    Span::Letters(range) => range.start,
                    Span::Lines(first, _) => text.numbered(*first).start,
                };
                (span, origin)
            }
            Target::Selection | Target::SelectedLines => {
                let Some(visual) = self.leave_visual(text) else { return false };
                is_visual = true;
                levels = command.times();
                let lines = visual.lines || *target == Target::SelectedLines;
                let origin = visual.origin(lines, text);
                let (start, last) = visual.ends();
                let span = if lines {
                    Span::Lines(text.number(start), text.number(last))
                } else {
                    Span::Letters(start..text.next(last))
                };
                (span, origin)
            }
            Target::Search { .. } => return false,
        };
        let span = match span {
            // A bracket may have an accent, or be joined to what is before it.
            Span::Letters(range) => Span::Letters(text.letter(range.start)..text.letter(range.end)),
            lines => lines,
        };
        let span = match span {
            Span::Letters(range) if operator == Operator::Delete && !is_visual => {
                // Lines with nothing left but blanks go whole.
                let (first, last) = (text.line(range.start), text.line(range.end));
                let is_lines = first.start != last.start
                    && range.start <= text.first_non_blank(first)
                    && text.over_blanks(range.end, last.text_end) == last.text_end;
                if is_lines {
                    Span::Lines(text.number(range.start), text.number(range.end))
                } else {
                    Span::Letters(range)
                }
            }
            span => span,
        };
        work.origin(origin);
        let is_object = matches!(target, Target::Object(_));
        self.apply(operator, &span, origin, command.register, levels, is_object, text, work)
    }

    #[expect(clippy::too_many_arguments, reason = "an operator is all of them")]
    fn apply(
        &mut self,
        operator: Operator,
        span: &Span,
        origin: usize,
        register: Option<char>,
        levels: usize,
        is_object: bool,
        text: &Text,
        work: &mut Work,
    ) -> bool {
        let taken = |span: &Span| match span {
            Span::Letters(range) => Register { text: text.string(range.clone()), lines: false },
            Span::Lines(first, last) => {
                let (first, last) = (text.numbered(*first), text.numbered(*last));
                let mut lines = text.string(first.start..last.end);
                if !last.has_ending() {
                    lines.push_str(LineEnding::for_new_lines(text.rope));
                }
                Register { text: lines, lines: true }
            }
        };
        match operator {
            Operator::Yank => {
                self.store(register, taken(span));
                work.at = origin;
            }
            Operator::Delete => match span {
                // Nothing in a block: the cursor goes there.
                Span::Letters(range) if range.is_empty() => {
                    work.at = range.start;
                    return is_object;
                }
                Span::Letters(range) => {
                    self.store(register, taken(span));
                    work.replace(range.clone(), "");
                    work.at = range.start;
                }
                Span::Lines(first, last) => {
                    self.store(register, taken(span));
                    let (from, to) = (text.numbered(*first), text.numbered(*last));
                    // The last line has no ending: the one before it goes.
                    let mut range = from.start..to.end;
                    if !to.has_ending() && *first > 0 {
                        range.start = text.numbered(first - 1).text_end;
                    }
                    work.replace(range, "");
                    let left = Text::new(&work.rope);
                    let line = left.numbered((*first).min(left.lines() - 1));
                    work.at = left.first_non_blank(line);
                }
            },
            Operator::Change => match span {
                Span::Letters(range) => {
                    if !range.is_empty() {
                        self.store(register, taken(span));
                    }
                    work.replace(range.clone(), "");
                    self.insert_at(range.start, work);
                }
                Span::Lines(first, last) => {
                    self.store(register, taken(span));
                    let line = text.numbered(*first);
                    let indent = text.string(line.start..text.first_non_blank(line));
                    work.replace(line.start..text.numbered(*last).text_end, &indent);
                    let insert = self.insert_at(line.start + indent.len(), work);
                    insert.indented = !indent.is_empty();
                }
            },
            Operator::Indent | Operator::Outdent | Operator::Reindent => {
                let (first, last) = match span {
                    Span::Letters(range) => {
                        let end = text.previous(range.end).max(range.start);
                        (text.number(range.start), text.number(end))
                    }
                    Span::Lines(first, last) => (*first, *last),
                };
                let changes = match operator {
                    Operator::Indent => self.indented(first, last, levels, text, work),
                    Operator::Outdent => Some(outdented(first, last, levels, text, work)),
                    _ => Some(Vec::new()),
                };
                let Some(changes) = changes else { return false };
                work.change(changes);
                let text = Text::new(&work.rope);
                work.at = text.first_non_blank(text.numbered(first));
            }
            Operator::Upper | Operator::Lower | Operator::Toggle => {
                let range = match span {
                    Span::Letters(range) => range.clone(),
                    Span::Lines(first, last) => {
                        text.numbered(*first).start..text.numbered(*last).text_end
                    }
                };
                work.recase(range, operator);
                work.at = origin;
            }
        }
        true
    }

    fn store(&mut self, name: Option<char>, new: Register) {
        if let Some(copied) = self.memory.store(name, new) {
            self.todo.push(Do::Copy(copied));
        }
    }

    /// One level more for each line with something in it, or None when that
    /// is more than a text may be.
    fn indented(
        &mut self,
        first: usize,
        last: usize,
        levels: usize,
        text: &Text,
        work: &Work,
    ) -> Option<Vec<Change>> {
        let unit = work.pane.indent.unit();
        let lines = last - first + 1;
        self.fits(unit.len().saturating_mul(levels).saturating_mul(lines), text)?;
        let unit = unit.repeat(levels);
        let lines = (first..=last).map(|line| text.numbered(line));
        let lines = lines.filter(|line| line.start < line.text_end);
        Some(lines.map(|line| Change::new(line.start..line.start, unit.as_str())).collect())
    }

    /// None, and why, when so much more is too much.
    pub(crate) fn fits(&mut self, more: usize, text: &Text) -> Option<()> {
        let most = usize::try_from(MAX_BYTES).unwrap_or(usize::MAX);
        if text.len().saturating_add(more) <= most {
            return Some(());
        }
        self.say("Too much text");
        None
    }

    pub(crate) fn toggle_letters(&mut self, times: usize, work: &mut Work) -> bool {
        let rope = work.rope.clone();
        let text = Text::new(&rope);
        let range = work.at..text.some(work.at, times).0;
        if range.is_empty() {
            return false;
        }
        work.origin(work.at);
        work.recase(range.clone(), Operator::Toggle);
        let made = work.rope.len() + range.end - rope.len();
        work.at = made;
        true
    }

    pub(crate) fn replace_letters(&mut self, with: &str, times: usize, work: &mut Work) -> bool {
        let rope = work.rope.clone();
        let text = Text::new(&rope);
        if let Some(visual) = self.leave_visual(&text) {
            let (start, last) = visual.ends();
            let (start, end) = if visual.lines {
                (text.line(start).start, text.line(last).end)
            } else {
                (start, text.next(last))
            };
            work.origin(visual.origin(visual.lines, &text));
            let with = if with == "\n" { " " } else { with };
            if self.fits((end - start).saturating_mul(with.len()), &text).is_none() {
                return false;
            }
            let mut new = String::with_capacity(end - start);
            let mut at = start;
            while at < end {
                let next = text.next(at);
                if text.byte(next - 1) == Some(b'\n') {
                    new.push_str(&text.string(at..next));
                } else {
                    new.push_str(with);
                }
                at = next;
            }
            work.replace(start..end, &new);
            work.at = start;
            return true;
        }
        let (end, letters) = text.some(work.at, times);
        if letters < times {
            return false;
        }
        work.origin(work.at);
        if with == "\n" {
            // One line's end for however many letters, and the indentation.
            let line = text.line(work.at);
            let end = text.over_blanks(end, line.text_end);
            let indent = line.start..text.first_non_blank(line).min(work.at);
            let new = LineEnding::for_new_lines(&rope).to_owned() + &text.string(indent.clone());
            work.replace(work.at..end, &new);
            work.at += new.len() - usize::from(!indent.is_empty());
            return true;
        }
        if self.fits(times.saturating_mul(with.len()), &text).is_none() {
            return false;
        }
        let mut new = with.repeat(times);
        if with == "\t" {
            new = work.pane.tab(text.column(work.at, work.pane.tab_width)) + &new[1..];
            new = new.replace('\t', &work.pane.tab(0));
        }
        work.replace(work.at..end, &new);
        work.at = Text::new(&work.rope).previous(work.at + new.len());
        true
    }

    pub(crate) fn join(&mut self, spaces: bool, command: &Command, work: &mut Work) -> bool {
        let rope = work.rope.clone();
        let text = Text::new(&rope);
        let (from, joins, origin) = if let Some(visual) = self.leave_visual(&text) {
            let (start, last) = visual.ends();
            let lines = text.number(last) - text.number(start);
            (start, lines.max(1), visual.origin(visual.lines, &text))
        } else {
            (work.at, command.times().max(2) - 1, work.at)
        };
        let mut line = text.line(from);
        let mut changes = Vec::new();
        // The line so far: nothing in it, or a blank at the end of the last
        // of those joined.
        let mut is_empty = line.start == line.text_end;
        let mut ends_blank = !is_empty && text.is_blank(line.text_end - 1);
        let mut growth = 0;
        let mut at = None;
        for _ in 0..joins {
            if !line.has_ending() {
                break;
            }
            let next = text.line(line.end);
            let start = if spaces { text.first_non_blank(next) } else { next.start };
            let is_nothing = start == next.text_end;
            let closes = text.byte(start) == Some(b')');
            let spaced = spaces && !is_nothing && !closes && !is_empty && !ends_blank;
            at = Some(line.text_end - growth);
            growth += start - line.text_end - usize::from(spaced);
            changes.push(Change::new(line.text_end..start, if spaced { " " } else { "" }));
            is_empty &= is_nothing;
            ends_blank = !is_nothing && text.is_blank(next.text_end - 1);
            line = next;
        }
        let Some(at) = at else {
            work.at = origin;
            return false;
        };
        work.origin(origin);
        work.change(changes);
        work.at = at;
        true
    }

    pub(crate) fn put(&mut self, before: bool, command: &Command, work: &mut Work) -> bool {
        let Some(register) = self.memory.read(command.register, work.pane.clipboard) else {
            return false;
        };
        let rope = work.rope.clone();
        let text = Text::new(&rope);
        let ending = LineEnding::for_new_lines(&rope);
        let mut put = with_endings(&register.text, ending);
        let times = command.times();
        if self.fits(put.len().saturating_add(ending.len()).saturating_mul(times), &text).is_none()
        {
            return false;
        }
        if register.lines && !put.ends_with('\n') {
            put.push_str(ending);
        }
        if let Some(visual) = self.leave_visual(&text) {
            work.origin(visual.origin(visual.lines, &text));
            let (start, last) = visual.ends();
            let (taken, new, at);
            if visual.lines {
                let last = text.line(last);
                taken = text.line(start).start..last.text_end;
                if !register.lines && !put.ends_with('\n') {
                    put.push_str(ending);
                }
                let mut lines = put.repeat(times);
                lines.truncate(lines.len() - ending.len());
                (new, at) = (lines, taken.start);
            } else {
                taken = start..text.next(last);
                let lines = if register.lines { ending } else { "" };
                new = lines.to_owned() + &put.repeat(times);
                at = start + lines.len();
            }
            let is_lines = visual.lines || register.lines;
            if !before {
                let mut old = text.string(taken.clone());
                if visual.lines {
                    old.push_str(ending);
                }
                self.store(None, Register { text: old, lines: visual.lines });
            }
            let end = taken.start + new.len();
            work.replace(taken, &new);
            let text = Text::new(&work.rope);
            work.at =
                if is_lines { text.first_non_blank(text.line(at)) } else { text.previous(end) };
            return true;
        }
        if put.is_empty() {
            return false;
        }
        work.origin(work.at);
        let line = text.line(work.at);
        let mut new = put.repeat(times);
        if register.lines {
            let mut at = if before { line.start } else { line.end };
            if !before && !line.has_ending() {
                // Under the last line, whose ending comes first.
                new.truncate(new.len() - ending.len());
                new.insert_str(0, ending);
                at = line.text_end;
            }
            work.replace(at..at, &new);
            let first = text.number(work.at) + usize::from(!before);
            let text = Text::new(&work.rope);
            work.at = text.first_non_blank(text.numbered(first));
        } else {
            let at = if before { work.at } else { text.after(work.at) };
            work.replace(at..at, &new);
            let text = Text::new(&work.rope);
            work.at = if new.contains('\n') { at } else { text.previous(at + new.len()) };
        }
        true
    }
}

fn outdented(first: usize, last: usize, levels: usize, text: &Text, work: &Work) -> Vec<Change> {
    let width = work.pane.indent.width(work.pane.tab_width).max(1);
    let mut changes = Vec::new();
    for line in first..=last {
        let line = text.numbered(line);
        let mut at = line.start;
        for _ in 0..levels {
            let begin = at;
            if text.byte(at) == Some(b'\t') {
                at += 1;
            } else {
                while at - begin < width && text.byte(at) == Some(b' ') {
                    at += 1;
                }
            }
            if at == begin {
                break;
            }
        }
        if at > line.start {
            changes.push(Change::new(line.start..at, ""));
        }
    }
    changes
}

impl Work<'_> {
    fn recase(&mut self, range: std::ops::Range<usize>, operator: Operator) {
        let old = self.rope.slice(range.clone());
        let new: String = old.chars().map(|char| cased(char, operator)).collect();
        if old != new.as_str() {
            self.replace(range, &new);
        }
    }
}
