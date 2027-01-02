//! Insert and replace modes: which keys are the pane's, what was typed for
//! `.` and a count to type again, and one undo step for all of it.

use std::ops::Range;

use overterm_text::{Edit, LineEnding, Rope, State, commands};

use crate::command::{Act, Place};
use crate::key::Key;
use crate::scan::Text;
use crate::{Again, Do, Pane, Vim, Work};

/// The blanks looked through after a new line's start, to know an indentation.
const MAX_INDENT: usize = 1 << 12;

/// The most times an insert is repeated that took letters out, which has to be
/// done as it was typed.
const MAX_ONE_BY_ONE: usize = 10_000;

/// An insert under way.
#[derive(Debug, Clone)]
pub(crate) struct Insert {
    /// What `.` will do, once it is known what was typed.
    pub again: Again,
    pub times: usize,
    /// The text before the command that began it.
    pub since: State,
    /// The text as last heard of.
    pub text: Rope,
    /// Where what was typed is.
    pub typed: Range<usize>,
    /// The letters taken out before and after it, which were there.
    pub taken: (usize, usize),
    /// What goes before each time but the first: the line `o` opens.
    pub opens: String,
    /// The caret's line has an indentation nobody typed, and nothing else.
    pub indented: bool,
    /// `R`: for each letter typed what it was typed over, and its length.
    pub over: Option<Vec<(String, usize)>>,
}

/// What `.` types.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Typed {
    pub text: String,
    pub taken: (usize, usize),
}

impl Vim {
    /// Insert mode, from a command that has done its part.
    pub(crate) fn insert_at(&mut self, at: usize, work: &mut Work) -> &mut Insert {
        work.at = at;
        self.goal = None;
        self.inserting.insert(Insert {
            again: Again::typing(),
            times: 1,
            since: work.pane.buffer.state(),
            text: work.rope.clone(),
            typed: at..at,
            taken: (0, 0),
            opens: String::new(),
            indented: false,
            over: None,
        })
    }

    pub(crate) fn insert(&mut self, place: Place, times: usize, work: &mut Work) -> bool {
        let rope = work.rope.clone();
        let text = Text::new(&rope);
        let line = text.line(work.at);
        let pane = work.pane;
        work.origin(work.at);
        let here = [work.at..work.at];
        let (at, opens) = match place {
            Place::Before => (work.at, None),
            Place::After => (text.after(work.at), None),
            Place::LineStart => (line.start, None),
            Place::FirstNonBlank => (text.first_non_blank(line), None),
            Place::LineEnd => (line.text_end, None),
            Place::Below => {
                let edit = commands::insert_line_below(&rope, &here, pane.indent, pane.language);
                (0, Some(edit))
            }
            Place::Above => (0, Some(commands::insert_line_above(&rope, &here))),
        };
        let Some(Edit { changes, selections }) = opens else {
            self.insert_at(at, work).times = times;
            return true;
        };
        let ending = LineEnding::for_new_lines(&rope);
        let indent: String =
            changes.iter().flat_map(|change| change.text.chars()).filter(is_blank).collect();
        work.change(changes);
        let at = selections.first().map_or(work.at, |caret| caret.start);
        let insert = self.insert_at(at, work);
        insert.times = times;
        insert.indented = !indent.is_empty();
        insert.opens = ending.to_owned() + &indent;
        true
    }

    /// `R`.
    pub(crate) fn type_over(&mut self, times: usize, work: &mut Work) -> bool {
        work.origin(work.at);
        let insert = self.insert_at(work.at, work);
        insert.times = times;
        insert.over = Some(Vec::new());
        true
    }

    /// Whether the key was taken: in insert mode the pane types.
    pub(crate) fn key_in_insert(&mut self, key: &Key, pane: &Pane) -> bool {
        let Some(insert) = &mut self.inserting else { return false };
        if key.is_escape() {
            self.end_insert(pane);
            return true;
        }
        let Some(over) = &mut insert.over else { return false };
        let caret = pane.selection.start.min(pane.buffer.text().len());
        let mut work = Work::new(pane, caret);
        work.origin(caret);
        let rope = work.rope.clone();
        let text = Text::new(&rope);
        if caret != insert.typed.end {
            insert.typed = caret..caret;
            over.clear();
        }
        if *key == Key::Backspace {
            if let Some((was, length)) = over.pop() {
                let start = caret.saturating_sub(length);
                work.replace(start..caret, &was);
                work.at = start;
                insert.typed.end = start;
            } else {
                work.at = text.previous(caret);
                insert.taken.0 += usize::from(work.at < caret);
                insert.typed = work.at..work.at;
            }
        } else {
            let Some(letter) = key.as_text() else { return false };
            let line = text.line(caret);
            let mut end = text.after(caret);
            let new = match letter {
                "\n" => {
                    // As Return does: the blanks after it don't come along.
                    end = text.over_blanks(caret, line.text_end);
                    let indent = line.start..text.first_non_blank(line).min(caret);
                    LineEnding::for_new_lines(&rope).to_owned() + &text.string(indent)
                }
                "\t" => pane.tab(text.column(caret, pane.tab_width)),
                letter => letter.to_owned(),
            };
            over.push((text.string(caret..end), new.len()));
            work.replace(caret..end, &new);
            work.at = caret + new.len();
            insert.typed.end = work.at;
        }
        insert.text = work.rope.clone();
        self.finish(work);
        true
    }

    /// Esc.
    pub(crate) fn end_insert(&mut self, pane: &Pane) {
        let Some(insert) = self.inserting.take() else { return };
        let since = insert.since;
        let mut work = Work::new(pane, pane.selection.start.min(pane.buffer.text().len()));
        work.origin(work.at);
        let mut again = insert.again.clone();
        again.typed = Some(self.close_insert(insert, &mut work));
        self.memory.kept().change = Some(again);
        self.goal = None;
        self.finish(work);
        self.todo.push(Do::Join(since));
    }

    /// The end of an insert, of a person's or of `.`: what the count asks for
    /// is typed again, and the cursor goes on the last letter.
    fn close_insert(&mut self, mut insert: Insert, work: &mut Work) -> Typed {
        let rope = work.rope.clone();
        let text = Text::new(&rope);
        let line = text.line(work.at);
        let typed = &mut insert.typed;
        typed.end = typed.end.clamp(typed.start.min(rope.len()), rope.len());
        typed.start = typed.start.min(typed.end);
        if insert.indented && text.is_blank_line(line) {
            work.replace(line.start..line.text_end, "");
            work.at = line.start;
            *typed = typed.start.min(line.start)..typed.end.min(line.start);
            if typed.start == typed.end {
                insert.opens.truncate(insert.opens.trim_end_matches(blank).len());
            }
        }
        let end = typed.end;
        let text = work.rope.slice(typed.clone()).to_string();
        let typed = Typed { text, taken: insert.taken };
        let more = insert.times - 1;
        if more > 0 && self.may_repeat(&insert, &typed, more, work) {
            work.at = end;
            if typed.taken == (0, 0) {
                let text = (insert.opens + &typed.text).repeat(more);
                work.type_at(&Typed { text, taken: (0, 0) }, insert.over.is_some());
            } else {
                for _ in 0..more {
                    work.replace(work.at..work.at, &insert.opens);
                    work.at += insert.opens.len();
                    work.type_at(&typed, insert.over.is_some());
                }
            }
        }
        let text = Text::new(&work.rope);
        if work.at > text.line(work.at).start {
            work.at = text.previous(work.at);
        }
        typed
    }

    fn may_repeat(&mut self, insert: &Insert, typed: &Typed, more: usize, work: &Work) -> bool {
        // Those that take letters out are made one by one.
        if typed.taken != (0, 0) && more > MAX_ONE_BY_ONE {
            self.say("Too many times");
            return false;
        }
        let one = insert.opens.len() + typed.text.len();
        self.fits(one.saturating_mul(more), &Text::new(&work.rope)).is_some()
    }

    /// `.` for a command that inserts: what was typed, typed again.
    pub(crate) fn type_again(&mut self, typed: &Typed, work: &mut Work) {
        let Some(mut insert) = self.inserting.take() else { return };
        work.type_at(typed, insert.over.is_some());
        insert.taken = typed.taken;
        insert.indented &= typed.text.is_empty();
        insert.typed = work.at - typed.text.len()..work.at;
        self.close_insert(insert, work);
    }

    /// The caret went elsewhere while inserting: what is typed there is
    /// another insert, undone and done again without this one.
    pub(crate) fn insert_elsewhere(&mut self, pane: &Pane) {
        let Some(insert) = &mut self.inserting else { return };
        let (since, state) = (insert.since, pane.buffer.state());
        let at = pane.selection.start.min(pane.buffer.text().len());
        *insert = Insert {
            again: Again::typing(),
            times: 1,
            since: state,
            text: pane.buffer.text().clone(),
            typed: at..at,
            taken: (0, 0),
            opens: String::new(),
            indented: false,
            over: insert.over.is_some().then(Vec::new),
        };
        if insert.over.is_some() {
            insert.again.command.act = Act::Replace;
        }
        self.goal = None;
        if since != state {
            self.todo.push(Do::Join(since));
        }
    }
}

impl Insert {
    /// The text changed, not by the engine: typed, most likely.
    pub fn follow(&mut self, text: &Rope, splices: &[overterm_text::Splice]) {
        let before = Text::new(&self.text);
        for splice in splices {
            let (start, end) = (splice.start, splice.old_end);
            let grown = splice.new_end as isize - splice.old_end as isize;
            if end < self.typed.start {
                self.typed.start = self.typed.start.saturating_add_signed(grown);
                self.typed.end = self.typed.end.saturating_add_signed(grown);
            } else if start <= self.typed.end {
                // The places of a splice are those of the text before all of
                // them, as long as they come last first.
                if start < self.typed.start {
                    self.taken.0 += before.letters(start..self.typed.start.min(before.len()));
                }
                if end > self.typed.end {
                    self.taken.1 += before.letters(self.typed.end..end.min(before.len()));
                }
                // What Backspace takes back is no longer right before the caret.
                let is_between = start < self.typed.end || splice.new_end > start;
                if is_between && let Some(over) = &mut self.over {
                    over.clear();
                }
                self.typed.start = self.typed.start.min(start);
                self.typed.end = self.typed.end.max(end).saturating_add_signed(grown);
                // Of several, the places aren't those of the text now.
                self.indented =
                    splices.len() == 1 && is_new_line(text, splice.start..splice.new_end);
            }
        }
        self.text = text.clone();
    }
}

fn blank(char: char) -> bool {
    char == ' ' || char == '\t'
}

fn is_blank(char: &char) -> bool {
    blank(*char)
}

/// Whether what was put in `range` is a line's end and an indentation.
fn is_new_line(text: &Rope, range: Range<usize>) -> bool {
    if range.end > text.len() || !(2..MAX_INDENT).contains(&range.len()) {
        return false;
    }
    let new = text.slice(range).to_string();
    let indent = new.strip_prefix("\r\n").or_else(|| new.strip_prefix('\n'));
    indent.is_some_and(|indent| !indent.is_empty() && indent.chars().all(blank))
}

impl Work<'_> {
    /// At the cursor, which goes after it: what is taken out goes first. Over
    /// what is there, Backspace only went back.
    fn type_at(&mut self, typed: &Typed, over: bool) {
        let mut start = self.at;
        {
            let text = Text::new(&self.rope);
            for _ in 0..typed.taken.0 {
                start = text.previous(start);
            }
        }
        if over {
            self.type_over(start, &typed.text);
        } else {
            self.replace(start..self.at, &typed.text);
        }
        self.at = start + typed.text.len();
        let mut end = self.at;
        {
            let text = Text::new(&self.rope);
            for _ in 0..typed.taken.1 {
                end = text.next(end);
            }
        }
        self.replace(self.at..end, "");
    }

    /// `new` over as many letters as it has, no further than the line's end.
    /// A new line in it, and its indentation, is typed over nothing.
    fn type_over(&mut self, at: usize, new: &str) {
        let mut letters = 0;
        let mut is_indent = false;
        for key in Key::typed(new) {
            match key {
                Key::Enter => is_indent = true,
                Key::Letter(letter) if is_indent && letter == " " => {}
                Key::Tab if is_indent => {}
                _ => {
                    is_indent = false;
                    letters += 1;
                }
            }
        }
        let end = Text::new(&self.rope).some(at, letters).0;
        self.replace(at..end, new);
    }
}
