//! The text's colours: parsed and looked up beside the interface, and read
//! from here as the view draws.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use gpui::{Context, HighlightStyle, SharedString, Task, Window};
use gpui_base::input::{
    EditorState, FoldRange, HighlightStyleResolver, InputHighlighter, InputHighlighterFactory,
};
use overterm_syntax::{Language, Symbol, Syntax, paint};
use overterm_text::{Cancel, Rope, Splice, position};

use crate::bridge::{Moved, moved};
use crate::pane::EditorPane;

/// The view gives a longer line no colours, and this is not asked for them.
pub(crate) const LONG_LINE: usize = 10_000;
/// The most that is looked up at once around what is seen, each way.
const AROUND: usize = 40_000;

/// With so much of the text changed in as many places, what was parsed is worth
/// nothing: telling the tree of it takes longer than a frame may, and a parse
/// that has it to start from no less than one that hasn't.
const MANY: usize = 1_000;
const MOST_OF_IT: usize = 1 << 20;

/// The colours of the part that is seen and of some more on both sides, which
/// the view reads as it draws.
#[derive(Debug, Default)]
pub(crate) struct Painted {
    covered: Range<usize>,
    runs: Vec<(Range<usize>, HighlightStyle)>,
}

impl Painted {
    /// What was coloured stays so where it goes, until it is looked up again.
    fn follow(&mut self, splices: &[Splice]) {
        self.covered =
            moved(splices, self.covered.start, false)..moved(splices, self.covered.end, true);
        let mut all = Moved::new(splices);
        self.runs.retain_mut(|(range, _)| {
            *range = all.go(range.start, false)..all.go(range.end, true);
            range.start < range.end
        });
    }

    /// `range` whole, in runs one after another, as the view wants it.
    fn within(&self, range: &Range<usize>) -> Vec<(Range<usize>, HighlightStyle)> {
        let first = self.runs.partition_point(|(run, _)| run.end <= range.start);
        let mut at = range.start;
        let mut styles = Vec::new();
        for (run, style) in &self.runs[first..] {
            let (start, end) = (run.start.max(at), run.end.min(range.end));
            if run.start >= range.end {
                break;
            }
            if start > at {
                styles.push((at..start, HighlightStyle::default()));
            }
            if end > start {
                styles.push((start..end, *style));
                at = end;
            }
        }
        if at < range.end {
            styles.push((at..range.end, HighlightStyle::default()));
        }
        styles
    }
}

/// `bytes`, from a line's start, without the lines the view gives no colours:
/// looked up, they would only be carried along with every key.
fn coloured(text: &Rope, bytes: Range<usize>) -> Vec<Range<usize>> {
    let mut parts: Vec<Range<usize>> = Vec::new();
    let (first, last) = (position::line(text, bytes.start), position::line(text, bytes.end));
    for line in first..=last {
        let start = position::line_start(text, line);
        let end = position::line_start(text, line + 1);
        if end - start > LONG_LINE {
            continue;
        }
        let end = end.min(bytes.end);
        match parts.last_mut() {
            Some(part) if part.end == start => part.end = end,
            _ if start < end => parts.push(start..end),
            _ => {}
        }
    }
    parts
}

/// What the view asks for colours as it draws. It parses nothing.
struct Reader {
    painted: Rc<RefCell<Painted>>,
}

impl InputHighlighter for Reader {
    fn language(&self) -> SharedString {
        SharedString::default()
    }

    fn update(
        &mut self,
        _: Option<gpui_base::input::InputEdit>,
        _: &Rope,
        _: bool,
        _: &mut Window,
        _: &mut Context<EditorState>,
    ) {
    }

    fn styles(
        &self,
        range: &Range<usize>,
        _: &dyn HighlightStyleResolver,
    ) -> Vec<(Range<usize>, HighlightStyle)> {
        self.painted.borrow().within(range)
    }

    fn fold_ranges(&self, _: &Rope) -> Vec<FoldRange> {
        Vec::new()
    }
}

/// The colours of one text.
#[derive(Default)]
pub(crate) struct Colors {
    syntax: Option<Syntax>,
    painted: Rc<RefCell<Painted>>,
    /// Goes up when what is painted isn't what the tree would say now.
    wanted: u64,
    shown: u64,
    parsing: Option<Task<()>>,
    looking: Option<Task<()>>,
    /// Edits since what is being looked up was asked for.
    since: Vec<Splice>,
}

impl Colors {
    /// For the view, which makes one of these when it first draws.
    pub fn reader(&self) -> InputHighlighterFactory {
        let painted = self.painted.clone();
        Rc::new(move |_| Some(Box::new(Reader { painted: painted.clone() })))
    }

    pub fn language(&self) -> Option<&'static Language> {
        self.syntax.as_ref().map(Syntax::language)
    }

    /// What finds the definitions in `text`, on another thread. None: nobody
    /// knows what they are in its language, or it is too large to be parsed.
    pub fn definitions(&self, text: &Rope) -> Option<impl FnOnce() -> Vec<Symbol> + use<>> {
        let syntax = self.syntax.as_ref()?;
        if syntax.is_plain() || !syntax.language().has_symbols() {
            return None;
        }
        // One that is parsed for the first time is parsed for this as well.
        let (tree, mut new) = (syntax.tree().cloned(), Syntax::new(syntax.language(), text));
        Some(move || {
            if tree.is_none()
                && let Some(parse) = new.parse()
            {
                new.finish(parse.run());
            }
            let tree = tree.as_ref().or(new.tree());
            tree.map_or(Vec::new(), |tree| tree.symbols(&Cancel::default()))
        })
    }

    /// Another language, or none, or another text altogether.
    pub fn reset(&mut self, language: Option<&'static Language>, text: &Rope) {
        self.syntax = language.map(|language| Syntax::new(language, text));
        (self.parsing, self.looking) = (None, None);
        self.repaint();
        if self.syntax.is_none() {
            *self.painted.borrow_mut() = Painted::default();
        }
    }

    /// What is painted is to be looked up again: other colours, another tree.
    pub fn repaint(&mut self) {
        self.wanted += 1;
    }

    /// What it gives back is of no use any more, and takes long to let go.
    pub fn follow(&mut self, text: &Rope, splices: &[Splice]) -> Option<Syntax> {
        let syntax = self.syntax.as_mut()?;
        self.painted.borrow_mut().follow(splices);
        if self.looking.is_some() {
            self.since.extend_from_slice(splices);
        }
        if splices.len() > MANY {
            let start = splices.iter().map(|splice| splice.start).min();
            let end = splices.iter().map(|splice| splice.old_end).max();
            if end.zip(start).is_some_and(|(end, start)| end - start > MOST_OF_IT) {
                return Some(std::mem::replace(syntax, Syntax::new(syntax.language(), text)));
            }
        }
        syntax.edit(text, splices);
        None
    }

    /// Whether what is seen has to be looked up, or nearly: with less than
    /// half a screen left on a side, scrolling would come to where nothing is.
    fn lacks(&self, seen: &Range<usize>, length: usize) -> bool {
        if self.looking.is_some() || self.syntax.as_ref().is_none_or(|one| one.tree().is_none()) {
            return false;
        }
        let half = (seen.len() / 2).min(AROUND / 2);
        let painted = self.painted.borrow();
        self.shown != self.wanted
            || painted.covered.start > seen.start.saturating_sub(half)
            || painted.covered.end < (seen.end + half).min(length)
    }
}

impl EditorPane {
    /// Parses what is new, over and over until nothing is.
    pub(crate) fn parse(&mut self, cx: &mut Context<Self>) {
        let Some(syntax) = &mut self.colors.syntax else { return };
        let had_colors = syntax.tree().is_some();
        let Some(parse) = syntax.parse() else {
            if had_colors && syntax.tree().is_none() {
                // Grown past what is parsed at all.
                *self.colors.painted.borrow_mut() = Painted::default();
            }
            return;
        };
        let parsed = cx.background_executor().spawn(async move { parse.run() });
        self.colors.parsing = Some(cx.spawn(async move |pane, cx| {
            let parsed = parsed.await;
            let _ = pane.update(cx, |pane, cx| {
                let colors = &mut pane.colors;
                if colors.syntax.as_mut().is_some_and(|syntax| syntax.finish(parsed)) {
                    colors.repaint();
                    if colors.syntax.as_ref().is_some_and(Syntax::is_plain) {
                        *colors.painted.borrow_mut() = Painted::default();
                    }
                    // It is drawn again, and what is seen then looked up.
                    cx.notify();
                }
                pane.parse(cx);
            });
        }));
    }

    pub(crate) fn lacks_colors(&self, seen: &Range<usize>) -> bool {
        self.colors.lacks(seen, self.text().len())
    }

    /// Looks up the colours of what is seen, and of as much on both sides.
    pub(crate) fn look_up_colors(&mut self, seen: Range<usize>, cx: &mut Context<Self>) {
        let text = self.document.buffer().text();
        if !self.colors.lacks(&seen, text.len()) {
            return;
        }
        let Some(tree) = self.colors.syntax.as_ref().and_then(Syntax::tree).cloned() else {
            return;
        };
        let around = seen.len().clamp(2_000, AROUND);
        let start = position::clamp(text, seen.start.saturating_sub(around));
        let end = position::clamp(text, seen.end + around);
        let bytes = position::line_start(text, position::line(text, start))..end;
        let text = text.clone();
        let styles = self.look.syntax.clone();
        let wanted = self.colors.wanted;
        let cancel = Cancel::default();
        let painted = cx.background_executor().spawn({
            let bytes = bytes.clone();
            async move {
                let mut runs = Vec::new();
                for part in coloured(&text, bytes) {
                    let spans = tree.highlights_within(part.clone(), &cancel);
                    runs.extend(paint(&spans, part, |name| styles.get(name)));
                }
                runs
            }
        });
        self.colors.since.clear();
        self.colors.looking = Some(cx.spawn(async move |pane, cx| {
            let runs = painted.await;
            let _ = pane.update(cx, |pane, cx| {
                let colors = &mut pane.colors;
                let mut painted = Painted { covered: bytes, runs };
                painted.follow(&std::mem::take(&mut colors.since));
                *colors.painted.borrow_mut() = painted;
                (colors.shown, colors.looking) = (wanted, None);
                pane.view.update(cx, |_, cx| cx.notify());
            });
        }));
    }

    /// For a test or a check of the app: nothing more is on its way.
    #[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
    pub(crate) fn is_coloured(&self) -> bool {
        let colors = &self.colors;
        colors.looking.is_none() && colors.shown == colors.wanted
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use overterm_text::{Buffer, Change, Edit, Kind};

    fn style(weight: f32) -> HighlightStyle {
        HighlightStyle { fade_out: Some(weight), ..Default::default() }
    }

    fn edited(painted: &mut Painted, text: &str, change: Change) {
        let mut buffer = Buffer::new(text);
        let edit = Edit { changes: vec![change], selections: vec![] };
        painted.follow(&buffer.edit(edit, Kind::Command, &[]).expect("of this text").splices);
    }

    #[test]
    fn endless_lines_are_left_out() {
        let long = "x".repeat(LONG_LINE + 1);
        let text = Rope::from(format!("a\nb\n{long}\nc\nd").as_str());
        let after = 4 + long.len() + 1;
        assert_eq!(coloured(&text, 0..text.len()), [0..4, after..after + 3]);
        assert_eq!(coloured(&text, 2..after + 1), [2..4, after..after + 1]);
        assert!(coloured(&Rope::from(long.as_str()), 0..long.len()).is_empty());
        assert!(coloured(&Rope::new(), 0..0).is_empty());
    }

    #[test]
    fn colours_go_where_their_text_goes() {
        let mut painted = Painted {
            covered: 0..10,
            runs: vec![(0..3, style(0.1)), (4..6, style(0.2)), (8..10, style(0.3))],
        };
        let text = "let ab = 1";
        // At a word's end: it goes on. Before a word: it doesn't.
        edited(&mut painted, text, Change::new(3..3, "xx"));
        assert_eq!(painted.runs[0].0, 0..5);
        assert_eq!((painted.runs[1].0.clone(), painted.covered.clone()), (6..8, 0..12));
        edited(&mut painted, "letxx ab = 1", Change::new(6..8, ""));
        assert_eq!(painted.runs.len(), 2);
        assert_eq!(painted.runs[1].0, 8..10);
    }

    #[test]
    fn what_is_asked_for_is_answered_whole() {
        let painted =
            Painted { covered: 0..10, runs: vec![(0..3, style(0.1)), (5..9, style(0.2))] };
        let plain = HighlightStyle::default();
        let runs = painted.within(&(2..12));
        let expected = [(2..3, style(0.1)), (3..5, plain), (5..9, style(0.2)), (9..12, plain)];
        assert_eq!(runs, expected);
        assert_eq!(painted.within(&(3..4)), [(3..4, plain)]);
    }
}
