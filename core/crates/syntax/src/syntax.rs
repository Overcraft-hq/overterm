//! A text's syntax tree, kept up with its edits.

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use overterm_text::position::{self, Point};
use overterm_text::{Cancel, Rope, Splice};
use tree_sitter::{InputEdit, ParseOptions, ParseState, Parser};

use crate::Language;

/// Past this a text stays plain: parsing it again after every edit would cost
/// more than the colours are worth.
pub const MAX_BYTES: usize = 8_000_000;

/// A parse that takes longer is given up, and the text stays plain. The
/// largest texts take a second or two; a grammar can take forever on a text
/// that isn't in its language.
const PARSE_TIME: Duration = Duration::from_secs(10);

/// More edits at once than this are told to the tree as one that covers them:
/// each takes a walk down the tree, 2 µs of the interface's thread, and a
/// whole file indented has one a line.
const MANY_EDITS: usize = 1_000;

/// The syntax of one open text. It stays on the interface's thread, where it
/// is told of every edit; the parsing is done elsewhere:
///
/// ```ignore
/// syntax.edit(buffer.text(), &applied.splices);
/// if let Some(parse) = syntax.parse() {
///     let parsed = elsewhere(move || parse.run()).await;
///     syntax.finish(parsed); // then parse() again: there may be newer edits
/// }
/// ```
pub struct Syntax {
    language: &'static Language,
    text: Rope,
    tree: Option<Tree>,
    /// The edits made since the parse that is under way began.
    since: Vec<InputEdit>,
    state: State,
    /// Which text it is: a parse of the one before a `reset` says nothing.
    generation: u64,
    cancel: Cancel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Stale,
    /// A parse is under way; whether the text changed since it began.
    Parsing {
        stale: bool,
    },
    Fresh,
    /// Too large, or it took too long.
    Plain,
}

impl fmt::Debug for Syntax {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "Syntax({}, {:?})", self.language.id, self.state)
    }
}

impl Drop for Syntax {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

impl Syntax {
    pub fn new(language: &'static Language, text: &Rope) -> Self {
        Self {
            language,
            text: text.clone(),
            tree: None,
            since: Vec::new(),
            state: State::Stale,
            generation: 0,
            cancel: Cancel::default(),
        }
    }

    pub fn language(&self) -> &'static Language {
        self.language
    }

    /// Another text, or the same in another language.
    pub fn reset(&mut self, language: &'static Language, text: &Rope) {
        let mut new = Self::new(language, text);
        new.generation = self.generation + 1;
        // The old one's parse is stopped as it goes.
        *self = new;
    }

    /// The text after `splices` were made to it, in their order.
    pub fn edit(&mut self, text: &Rope, splices: &[Splice]) {
        self.text = text.clone();
        let edits: Vec<_> = if splices.len() > MANY_EDITS {
            covering(text, splices).into_iter().collect()
        } else {
            splices.iter().map(input_edit).collect()
        };
        if let Some(tree) = &mut self.tree {
            // What it knew moves with the text, until it is parsed again.
            tree.edit(text, &edits);
        }
        match &mut self.state {
            State::Parsing { stale } => {
                *stale = true;
                self.since.extend(edits);
            }
            State::Plain if self.tree.is_none() => {}
            state => *state = State::Stale,
        }
    }

    /// What there is to parse, to be run on another thread and given back to
    /// [`Self::finish`]. None: nothing changed, or one is under way.
    pub fn parse(&mut self) -> Option<Parse> {
        if self.state != State::Stale {
            return None;
        }
        if self.text.len() > MAX_BYTES {
            self.state = State::Plain;
            self.tree = None;
            return None;
        }
        self.state = State::Parsing { stale: false };
        self.since.clear();
        Some(Parse {
            language: self.language,
            text: self.text.clone(),
            old: self.tree.as_ref().map(|tree| tree.tree.clone()),
            generation: self.generation,
            cancel: self.cancel.clone(),
        })
    }

    /// Whether the highlights are other than they were.
    pub fn finish(&mut self, parsed: Parsed) -> bool {
        let State::Parsing { stale } = self.state else { return false };
        if parsed.generation != self.generation {
            return false;
        }
        let Some(mut tree) = parsed.tree else {
            self.state = State::Plain;
            return self.tree.take().is_some();
        };
        if stale {
            tree.edit(&self.text, &self.since);
        }
        self.since.clear();
        self.state = if stale { State::Stale } else { State::Fresh };
        self.tree = Some(tree);
        true
    }

    /// The tree as it is now: the text's, or while a parse is under way the
    /// last one's, moved with the edits. None: nothing is known, or the text
    /// stays plain.
    pub fn tree(&self) -> Option<&Tree> {
        self.tree.as_ref()
    }

    /// It is too large, or took too long: it has no highlights.
    pub fn is_plain(&self) -> bool {
        self.state == State::Plain
    }
}

/// A parse to be run.
pub struct Parse {
    language: &'static Language,
    text: Rope,
    old: Option<tree_sitter::Tree>,
    generation: u64,
    cancel: Cancel,
}

impl fmt::Debug for Parse {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "Parse({}, {} bytes)", self.language.id, self.text.len())
    }
}

/// What a parse gave.
#[derive(Debug)]
pub struct Parsed {
    tree: Option<Tree>,
    generation: u64,
}

impl Parse {
    /// Takes as long as the text is long the first time, and after an edit
    /// about as long as the edit; never past ten seconds.
    pub fn run(self) -> Parsed {
        self.run_within(PARSE_TIME)
    }

    fn run_within(self, time: Duration) -> Parsed {
        let mut parser = Parser::new();
        let grammar = &self.language.compiled.grammar;
        let tree = parser
            .set_language(grammar)
            .ok()
            .and_then(|()| parse(&mut parser, &self.text, self.old.as_ref(), time, &self.cancel));
        let tree = tree.map(|tree| Tree {
            language: self.language,
            text: self.text,
            tree,
            injected: Arc::default(),
        });
        Parsed { tree, generation: self.generation }
    }
}

/// None: it was cancelled, or took too long.
pub(crate) fn parse(
    parser: &mut Parser,
    text: &Rope,
    old: Option<&tree_sitter::Tree>,
    time: Duration,
    cancel: &Cancel,
) -> Option<tree_sitter::Tree> {
    let end = Instant::now() + time;
    let mut stop = |_: &ParseState| cancel.is_cancelled() || Instant::now() > end;
    let mut read = |at: usize, _| {
        if at >= text.len() {
            return &[][..];
        }
        let (chunk, start) = text.chunk(at);
        &chunk.as_bytes()[at - start..]
    };
    let options = ParseOptions::new().progress_callback(&mut stop);
    let tree = parser.parse_with_options(&mut read, old, Some(options));
    if tree.is_none() {
        // Else the next one goes on from where this one stopped.
        parser.reset();
    }
    tree
}

/// A text's tree with that text, to ask for highlights on any thread. A copy
/// costs nothing.
#[derive(Clone)]
pub struct Tree {
    pub(crate) language: &'static Language,
    pub(crate) text: Rope,
    pub(crate) tree: tree_sitter::Tree,
    pub(crate) injected: Arc<Injected>,
}

/// The other languages inside this text that were parsed while asking: a
/// page's script is parsed once, not for every scroll.
pub(crate) type Injected =
    Mutex<HashMap<(&'static str, Vec<(usize, usize)>), Option<tree_sitter::Tree>>>;

impl fmt::Debug for Tree {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "Tree({}, {} bytes)", self.language.id, self.text.len())
    }
}

impl Tree {
    fn edit(&mut self, text: &Rope, edits: &[InputEdit]) {
        self.text = text.clone();
        for edit in edits {
            self.tree.edit(edit);
        }
        self.injected = Arc::default();
    }

    /// The tree in tree-sitter's own words, for tests.
    pub fn to_sexp(&self) -> String {
        self.tree.root_node().to_sexp()
    }
}

/// One edit from the first of `splices` to the last, which are told last
/// first; `text` is the one after them.
fn covering(text: &Rope, splices: &[Splice]) -> Option<InputEdit> {
    let (last, first) = (splices.first()?, splices.last()?);
    let grown: isize =
        splices.iter().map(|splice| splice.new_end as isize - splice.old_end as isize).sum();
    let new_end = last.old_end.saturating_add_signed(grown);
    Some(InputEdit {
        start_byte: first.start,
        old_end_byte: last.old_end,
        new_end_byte: new_end,
        start_position: in_tree(first.start_point),
        old_end_position: in_tree(last.old_end_point),
        new_end_position: in_tree(position::point(text, new_end)),
    })
}

fn in_tree(point: Point) -> tree_sitter::Point {
    tree_sitter::Point { row: point.line, column: point.column }
}

fn input_edit(splice: &Splice) -> InputEdit {
    InputEdit {
        start_byte: splice.start,
        old_end_byte: splice.old_end,
        new_end_byte: splice.new_end,
        start_position: in_tree(splice.start_point),
        old_end_position: in_tree(splice.old_end_point),
        new_end_position: in_tree(splice.new_end_point),
    }
}

#[cfg(test)]
mod tests {
    use overterm_text::{Buffer, Change, Edit, Kind};

    use super::*;

    #[test]
    fn a_parse_that_takes_too_long_is_given_up() {
        let json = Language::named("json").expect("known");
        let text = Rope::from_str(&"[1, 2, 3, ".repeat(100_000));
        let mut syntax = Syntax::new(json, &text);
        let parse = syntax.parse().expect("new");
        syntax.finish(parse.run_within(Duration::ZERO));
        assert!(syntax.is_plain() && syntax.tree().is_none());
        // It isn't tried again at every key.
        syntax.edit(&text, &[]);
        assert!(syntax.parse().is_none());
    }

    #[test]
    fn many_edits_at_once_are_parsed_as_they_are() {
        let rust = Language::named("rust").expect("known");
        let lines = MANY_EDITS + 5;
        let mut buffer = Buffer::new("fn a() { \"é\" }\n".repeat(lines).as_str());
        let mut syntax = Syntax::new(rust, buffer.text());
        let parse = syntax.parse().expect("new");
        syntax.finish(parse.run());
        // A line more at every line but the first, and the last one's end.
        let starts = (1..=lines).map(|line| position::line_start(buffer.text(), line));
        let changes = starts.map(|start| Change::new(start..start, "// b\n  ")).collect();
        let edit = Edit { changes, selections: vec![] };
        let applied = buffer.edit(edit, Kind::Command, &[]).expect("of this text");
        let covers = covering(buffer.text(), &applied.splices).expect("there are some");
        assert_eq!((covers.start_byte, covers.start_position.row), (16, 1));
        assert_eq!(
            (covers.new_end_byte, covers.new_end_position.row),
            (buffer.text().len(), 2 * lines)
        );
        syntax.edit(buffer.text(), &applied.splices);
        let parse = syntax.parse().expect("edited");
        syntax.finish(parse.run());

        let mut fresh = Syntax::new(rust, buffer.text());
        let parse = fresh.parse().expect("new");
        fresh.finish(parse.run());
        let sexp = |syntax: &Syntax| syntax.tree().expect("parsed").to_sexp();
        assert_eq!(sexp(&syntax), sexp(&fresh));
    }

    #[test]
    fn a_closed_texts_parse_stops() {
        let json = Language::named("json").expect("known");
        let text = Rope::from_str(&"[1, 2, 3, ".repeat(100_000));
        let mut syntax = Syntax::new(json, &text);
        let parse = syntax.parse().expect("new");
        drop(syntax);
        assert!(parse.run().tree.is_none());
    }
}
