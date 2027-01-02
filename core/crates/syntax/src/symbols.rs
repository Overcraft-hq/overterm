//! What is defined in a text, where no language server says it.

use std::cmp::Reverse;
use std::ops::Range;

use overterm_text::{Cancel, position};
use tree_sitter::{
    CaptureQuantifier, Node, Query, QueryCursor, QueryCursorOptions, QueryCursorState,
    StreamingIterator,
};

use crate::highlight::{MATCHES, RopeText, node_text};
use crate::syntax::Tree;

const DEFINITION: &str = "definition.";

/// A function, a type, a constant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Symbol {
    pub name: String,
    /// "function", "method", "class", "struct", "enum", "interface", "module",
    /// "type", "constant", "property", "field", "macro".
    pub kind: &'static str,
    /// All of it, in bytes of the text.
    pub range: Range<usize>,
    pub name_range: Range<usize>,
    /// How many others it is in.
    pub depth: usize,
}

/// Without the patterns for where a name is used, which most matches would be
/// of.
pub(crate) fn only_definitions(mut query: Query) -> Query {
    let names = query.capture_names().iter();
    let defines: Vec<bool> = names.map(|name| name.starts_with(DEFINITION)).collect();
    for pattern in 0..query.pattern_count() {
        let uses = query.capture_quantifiers(pattern).iter().zip(&defines);
        if !uses.into_iter().any(|(uses, defines)| *defines && *uses != CaptureQuantifier::Zero) {
            query.disable_pattern(pattern);
        }
    }
    query
}

impl Tree {
    /// All that is defined in the text, each before what is in it; what is in
    /// another language inside it is left out. As long as the text is long.
    pub fn symbols(&self, cancel: &Cancel) -> Vec<Symbol> {
        let Some(query) = &self.language.compiled.tags else { return Vec::new() };
        let text = &self.text;
        let names = query.capture_names();
        let mut stop = |_: &QueryCursorState| cancel.is_cancelled();
        let options = QueryCursorOptions::new().progress_callback(&mut stop);
        let mut cursor = QueryCursor::new();
        cursor.set_match_limit(MATCHES);
        let mut matches =
            cursor.matches_with_options(query, self.tree.root_node(), RopeText(text), options);
        let mut found = Vec::new();
        while let Some(matched) = matches.next() {
            let (mut name, mut definition) = (None, None);
            for capture in matched.captures {
                match names[capture.index as usize] {
                    "name" => name = Some(capture.node),
                    other => {
                        if let Some(kind) = other.strip_prefix(DEFINITION) {
                            definition = Some((capture.node, kind));
                        }
                    }
                }
            }
            let Some((name, (node, kind))) = name.zip(definition) else { continue };
            let node = whole(node, name);
            // A tree that waits for its parse may say places inside a letter.
            let bytes = |node: Node| {
                position::clamp(text, node.start_byte())..position::clamp(text, node.end_byte())
            };
            let (range, name_range) = (bytes(node), bytes(name));
            if !name_range.is_empty() {
                let kind = if kind == "class" { of_type(node) } else { kind };
                found.push((name_range, range, matched.pattern_index, kind, node_text(text, name)));
            }
        }
        // Several patterns may find one: the first says what it is, as in
        // tree-sitter's own tags, and the closest around it is all of it.
        found.sort_by_key(|(name, range, pattern, ..)| {
            (name.start, name.end, *pattern, range.len())
        });
        found.dedup_by(|next, first| {
            let is_same = next.0 == first.0;
            if is_same && next.1.len() < first.1.len() {
                first.1 = next.1.clone();
            }
            is_same
        });
        found.sort_by_key(|(name, range, ..)| (range.start, Reverse(range.end), name.start));
        let mut around: Vec<Range<usize>> = Vec::new();
        let symbol = |(name_range, range, _, kind, name): (_, Range<usize>, _, _, _)| {
            while around.last().is_some_and(|one| one.end < range.end || *one == range) {
                around.pop();
            }
            let depth = around.len();
            around.push(range.clone());
            Symbol { name, kind, range, name_range, depth }
        };
        found.into_iter().map(symbol).collect()
    }
}

/// All of what is defined, where the query names something else.
fn whole<'a>(definition: Node<'a>, name: Node<'a>) -> Node<'a> {
    let is_in = |node: Node, outer: Node| {
        outer.start_byte() <= node.start_byte() && node.end_byte() <= outer.end_byte()
    };
    // Swift's methods are said to be their class's, whose name is another.
    let own = definition.child_by_field_name("name");
    let mut node = match own.is_some_and(|own| !is_in(name, own)) {
        true => name.parent().unwrap_or(definition),
        false => definition,
    };
    // Of a function in C++ only what is before its body.
    while let Some(parent) = node.parent()
        && parent.child_by_field_name("declarator") == Some(node)
    {
        node = parent;
    }
    node
}

/// The queries call every type a class.
fn of_type(node: Node) -> &'static str {
    // Swift's own are all one kind of node.
    let word = node.child_by_field_name("declaration_kind").unwrap_or(node).kind();
    ["struct", "enum"].into_iter().find(|kind| word.starts_with(kind)).unwrap_or("class")
}
