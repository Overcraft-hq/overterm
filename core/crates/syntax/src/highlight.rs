//! The highlights of a part of a text.

use std::collections::{BTreeMap, HashMap};
use std::ops::Range;
use std::time::Duration;

use overterm_text::{Cancel, Rope, position};
use tree_sitter::{
    Node, Parser, Query, QueryCursor, QueryCursorOptions, QueryCursorState, StreamingIterator,
    TextProvider,
};

use crate::Language;
use crate::syntax::{Tree, parse};

/// A language inside another inside another (Markdown, a fence, its script)
/// stops here.
const MAX_DEPTH: usize = 3;
/// What one inside another is given to be parsed in; else it stays plain.
const INJECTED_TIME: Duration = Duration::from_millis(200);
/// How many of those are kept for the next time.
const MAX_KEPT: usize = 1000;
/// How many matches a query may have begun at once.
pub(crate) const MATCHES: u32 = 2048;

/// Bytes of the text, and Helix's name for what they are:
/// `keyword.control.return`. A theme that doesn't know a name takes the
/// nearest: `keyword.control`, then `keyword`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    pub range: Range<usize>,
    pub name: &'static str,
}

impl Tree {
    /// What there is in `lines`, and in the languages inside them, in the
    /// order to paint it: a later one goes over an earlier ([`paint`] makes
    /// one style a place of them). One may begin before the lines, or end
    /// after. Cancelled, it is what was found by then.
    pub fn highlights(&self, lines: Range<usize>, cancel: &Cancel) -> Vec<Span> {
        let start = position::line_start(&self.text, lines.start);
        self.highlights_within(start..position::line_start(&self.text, lines.end), cancel)
    }

    /// The same for bytes: a part of a line too long to colour whole.
    pub fn highlights_within(&self, bytes: Range<usize>, cancel: &Cancel) -> Vec<Span> {
        let mut asked = Asked { of: self, bytes, cancel, parsers: HashMap::new(), spans: vec![] };
        asked.collect(self.language, &self.tree, 0);
        asked.spans
    }
}

struct Asked<'a> {
    of: &'a Tree,
    bytes: Range<usize>,
    cancel: &'a Cancel,
    parsers: HashMap<&'static str, Parser>,
    spans: Vec<Span>,
}

/// Another language's part of the text.
struct Injection {
    language: &'static Language,
    ranges: Vec<tree_sitter::Range>,
}

impl Asked<'_> {
    fn collect(&mut self, language: &'static Language, tree: &tree_sitter::Tree, depth: usize) {
        if let Some(query) = &language.compiled.highlights {
            self.captures(query, tree.root_node());
        }
        if depth == MAX_DEPTH || self.cancel.is_cancelled() {
            return;
        }
        for injection in self.injections(language, tree.root_node()) {
            if let Some(tree) = self.injected(&injection) {
                self.collect(injection.language, &tree, depth + 1);
            }
        }
    }

    fn cursor(&self) -> QueryCursor {
        let mut cursor = QueryCursor::new();
        cursor.set_match_limit(MATCHES);
        cursor.set_byte_range(self.bytes.clone());
        cursor
    }

    fn captures(&mut self, query: &'static Query, root: Node) {
        let text = &self.of.text;
        let cancel = self.cancel;
        let mut stop = |_: &QueryCursorState| cancel.is_cancelled();
        let options = QueryCursorOptions::new().progress_callback(&mut stop);
        let mut cursor = self.cursor();
        let mut captures = cursor.captures_with_options(query, root, RopeText(text), options);
        let names = query.capture_names();
        let mut found = Vec::new();
        while let Some((matched, index)) = captures.next() {
            let capture = matched.captures[*index];
            let name = names[capture.index as usize];
            // Helix's own (`@_name`) are for the predicates alone.
            if name.starts_with('_') || name == "spell" || name == "nospell" {
                continue;
            }
            // A tree that waits for its parse may say places inside a letter.
            let start = position::clamp(text, capture.node.start_byte());
            let end = position::clamp(text, capture.node.end_byte());
            if start < end {
                found.push((start, end, matched.pattern_index, name));
            }
        }
        // What is around goes under what is inside; for the same bytes the
        // later pattern goes over the earlier.
        found.sort_by_key(|(start, end, pattern, _)| (*start, usize::MAX - end, *pattern));
        self.spans.extend(
            found.into_iter().map(|(start, end, _, name)| Span { range: start..end, name }),
        );
    }

    /// The other languages in the bytes asked for: a fence's, the inline
    /// Markdown of every paragraph, a page's script. The parts of a combined
    /// one are one text together.
    fn injections(&self, language: &'static Language, root: Node) -> Vec<Injection> {
        let Some(query) = &language.compiled.injections else { return Vec::new() };
        let text = &self.of.text;
        let mut separate = Vec::new();
        let mut combined: Vec<(usize, Injection)> = Vec::new();
        let mut cursor = self.cursor();
        let mut stop = |_: &QueryCursorState| self.cancel.is_cancelled();
        let options = QueryCursorOptions::new().progress_callback(&mut stop);
        let mut matches = cursor.matches_with_options(query, root, RopeText(text), options);
        while let Some(matched) = matches.next() {
            let settings = query.property_settings(matched.pattern_index);
            let setting = |key: &str| settings.iter().find(|one| &*one.key == key);
            let mut name = setting("injection.language")
                .and_then(|one| one.value.as_deref())
                .map(str::to_owned);
            let mut content = Vec::new();
            for capture in matched.captures {
                match query.capture_names()[capture.index as usize] {
                    "injection.language" => name = Some(node_text(text, capture.node)),
                    "injection.content" => content.push(capture.node),
                    _ => {}
                }
            }
            let Some(language) = name.as_deref().and_then(Language::named) else { continue };
            let children = if setting("injection.include-children").is_some() {
                Children::Kept
            } else if setting("injection.include-unnamed-children").is_some() {
                Children::UnnamedKept
            } else {
                Children::Left
            };
            let ranges: Vec<_> =
                content.into_iter().flat_map(|node| ranges(node, children)).collect();
            if ranges.is_empty() {
                continue;
            }
            if setting("injection.combined").is_none() {
                separate.push(Injection { language, ranges });
                continue;
            }
            let pattern = matched.pattern_index;
            match combined.iter_mut().find(|(of, one)| *of == pattern && one.language == language) {
                Some((_, one)) => one.ranges.extend(ranges),
                None => combined.push((pattern, Injection { language, ranges })),
            }
        }
        separate.extend(combined.into_iter().map(|(_, one)| one));
        separate
    }

    /// Its tree over just its ranges, so that its places are the text's.
    fn injected(&mut self, injection: &Injection) -> Option<tree_sitter::Tree> {
        let mut ranges = injection.ranges.clone();
        ranges.sort_by_key(|range| range.start_byte);
        let places = ranges.iter().map(|range| (range.start_byte, range.end_byte)).collect();
        let key = (injection.language.id, places);
        let kept = || self.of.injected.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(tree) = kept().get(&key) {
            return tree.clone();
        }
        let parser = self.parsers.entry(injection.language.id).or_insert_with(|| {
            let mut parser = Parser::new();
            // Refused, it gives no tree: the part stays plain.
            let _ = parser.set_language(&injection.language.compiled.grammar);
            parser
        });
        parser.set_included_ranges(&ranges).ok()?;
        let tree = parse(parser, &self.of.text, None, INJECTED_TIME, self.cancel);
        if !self.cancel.is_cancelled() {
            let mut kept = kept();
            if kept.len() >= MAX_KEPT {
                kept.clear();
            }
            kept.insert(key, tree.clone());
        }
        tree
    }
}

/// What of a node's children belongs to the language injected in it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Children {
    /// None: the `> ` of a quoted fence is Markdown, not the fence's language.
    Left,
    UnnamedKept,
    Kept,
}

fn ranges(node: Node, children: Children) -> Vec<tree_sitter::Range> {
    if children == Children::Kept {
        return vec![node.range()];
    }
    let mut ranges = Vec::new();
    let mut rest = node.range();
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if children == Children::UnnamedKept && !child.is_named() {
            continue;
        }
        if child.start_byte() > rest.start_byte {
            ranges.push(tree_sitter::Range {
                end_byte: child.start_byte(),
                end_point: child.start_position(),
                ..rest
            });
        }
        rest.start_byte = child.end_byte();
        rest.start_point = child.end_position();
    }
    if rest.end_byte > rest.start_byte {
        ranges.push(rest);
    }
    ranges
}

pub(crate) fn node_text(text: &Rope, node: Node) -> String {
    RopeText(text).text(node).collect()
}

/// The text a query's predicates read.
pub(crate) struct RopeText<'a>(pub &'a Rope);

impl<'a> TextProvider<&'a str> for RopeText<'a> {
    type I = overterm_text::Chunks<'a>;

    fn text(&mut self, node: Node) -> Self::I {
        let start = position::clamp(self.0, node.start_byte());
        let end = position::clamp(self.0, node.end_byte()).max(start);
        self.0.slice(start..end).chunks()
    }
}

/// One style a place: `spans` painted in their order, a later one over an
/// earlier, within `bytes`. `style` says a name's; one it has none for lets
/// what is under it through. What comes back is in the text's order and
/// doesn't overlap; what has no style is left out.
pub fn paint<S: Clone + PartialEq>(
    spans: &[Span],
    bytes: Range<usize>,
    style: impl Fn(&'static str) -> Option<S>,
) -> Vec<(Range<usize>, S)> {
    // From the top down: each takes what nothing above it took.
    let mut free = BTreeMap::from([(bytes.start, bytes.end)]);
    let mut painted = Vec::new();
    for span in spans.iter().rev() {
        let Some(style) = style(span.name) else { continue };
        let mut before = span.range.end;
        while let Some((&start, &end)) = free.range(..before).next_back() {
            if end <= span.range.start {
                break;
            }
            let taken = start.max(span.range.start)..end.min(span.range.end);
            free.remove(&start);
            if start < taken.start {
                free.insert(start, taken.start);
            }
            if taken.end < end {
                free.insert(taken.end, end);
            }
            before = start;
            if !taken.is_empty() {
                painted.push((taken, style.clone()));
            }
        }
    }
    painted.sort_by_key(|(range, _)| range.start);
    painted.dedup_by(|next, last| {
        let joins = last.0.end == next.0.start && last.1 == next.1;
        if joins {
            last.0.end = next.0.end;
        }
        joins
    });
    painted
}
