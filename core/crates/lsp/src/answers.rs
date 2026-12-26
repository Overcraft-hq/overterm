//! What servers answer, in one shape each.
//!
//! A server may answer most things in several forms (a list or an object that
//! holds one, places or links to them, three kinds of text), and one odd item
//! in a list loses that item, not the answer. Ranges in the text that was
//! asked about are its bytes; those in other files are the server's own, until
//! that file's text is at hand ([`Location::bytes`]).

use std::path::PathBuf;

use overterm_text::{Change, Rope, Selection};
use serde_json::Value;

use crate::place::{Encoding, Position, Range};
use crate::uri;

/// The text an answer is about, and how the server counts in it.
pub(crate) struct About<'a> {
    pub(crate) text: &'a Rope,
    pub(crate) encoding: Encoding,
}

impl About<'_> {
    fn bytes(&self, value: &Value) -> Option<Selection> {
        Some(self.encoding.bytes(self.text, range(value)?))
    }

    fn change(&self, value: &Value) -> Option<Change> {
        // An edit that offers two ranges: the one that leaves the rest of the
        // word.
        let range = self.bytes(&value["range"]).or_else(|| self.bytes(&value["insert"]))?;
        Some(Change::new(range, string(&value["newText"])?))
    }

    pub(crate) fn changes(&self, value: &Value) -> Vec<Change> {
        list(value).filter_map(|edit| self.change(edit)).collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    Error,
    Warning,
    Information,
    Hint,
}

/// What a server has against a part of a text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub range: Selection,
    /// An error where the server doesn't say.
    pub severity: Severity,
    pub message: String,
    pub source: Option<String>,
    pub code: Option<String>,
}

impl Diagnostic {
    pub(crate) fn read(value: &Value, about: &About) -> Option<Self> {
        let code = &value["code"];
        Some(Self {
            range: about.bytes(&value["range"])?,
            severity: match value["severity"].as_u64() {
                Some(2) => Severity::Warning,
                Some(3) => Severity::Information,
                Some(4) => Severity::Hint,
                _ => Severity::Error,
            },
            message: string(&value["message"]).unwrap_or_default(),
            source: string(&value["source"]),
            code: string(code).or_else(|| code.as_i64().map(|code| code.to_string())),
        })
    }
}

/// What may be typed at a place.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Completions {
    pub items: Vec<Completion>,
    /// There are more: ask again when more is typed, don't pick from these.
    pub is_incomplete: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Completion {
    pub label: String,
    /// The protocol's `CompletionItemKind`: 2 a method, 3 a function, 6 a
    /// variable, 7 a class, 14 a keyword.
    pub kind: Option<u8>,
    pub detail: Option<String>,
    /// Markdown.
    pub documentation: Option<String>,
    /// What it puts in.
    pub text: String,
    /// `text` has `$1`, `${2:name}` and `$0` in it.
    pub is_snippet: bool,
    /// What it takes the place of; where the server doesn't say, the word
    /// before the caret.
    pub replaces: Option<Selection>,
    /// Made with it, elsewhere in the text: an import.
    pub also: Vec<Change>,
    /// What to sort and to match it by, where not by its label.
    pub sort_text: Option<String>,
    pub filter_text: Option<String>,
}

impl Completions {
    pub(crate) fn read(value: &Value, about: &About) -> Self {
        let items = if value.is_array() { value } else { &value["items"] };
        Self {
            items: list(items).filter_map(|item| Completion::read(item, about)).collect(),
            is_incomplete: value["isIncomplete"].as_bool().unwrap_or(false),
        }
    }
}

impl Completion {
    fn read(value: &Value, about: &About) -> Option<Self> {
        let label = string(&value["label"])?;
        let (replaces, text) = match about.change(&value["textEdit"]) {
            Some(Change { range, text }) => (Some(range), Some(text)),
            None => (None, string(&value["insertText"])),
        };
        Some(Self {
            kind: kind(&value["kind"]),
            detail: string(&value["detail"]),
            documentation: markdown(&value["documentation"]),
            text: text.unwrap_or_else(|| label.clone()),
            is_snippet: value["insertTextFormat"] == 2,
            replaces,
            also: about.changes(&value["additionalTextEdits"]),
            sort_text: string(&value["sortText"]),
            filter_text: string(&value["filterText"]),
            label,
        })
    }
}

/// What a server knows of what is at a place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hover {
    pub markdown: String,
    /// What it is about.
    pub range: Option<Selection>,
}

impl Hover {
    /// Nothing where the server has no words.
    pub(crate) fn read(value: &Value, about: &About) -> Option<Self> {
        let contents = &value["contents"];
        let markdown = match contents.as_array() {
            Some(parts) => parts.iter().filter_map(markdown).collect::<Vec<_>>().join("\n\n"),
            None => markdown(contents)?,
        };
        (!markdown.is_empty()).then(|| Self { markdown, range: about.bytes(&value["range"]) })
    }
}

/// The signatures of the call the caret is in.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SignatureHelp {
    pub signatures: Vec<Signature>,
    active: usize,
    active_parameter: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Signature {
    pub label: String,
    /// Markdown.
    pub documentation: Option<String>,
    pub parameters: Vec<Parameter>,
    active_parameter: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Parameter {
    /// Where its signature's label has it, in bytes; nothing if it can't be
    /// told.
    pub place: Option<Selection>,
    /// Markdown.
    pub documentation: Option<String>,
}

impl SignatureHelp {
    pub(crate) fn read(value: &Value) -> Self {
        let signatures: Vec<_> = list(&value["signatures"]).filter_map(Signature::read).collect();
        // Servers do name one past the last.
        let last = signatures.len().saturating_sub(1);
        let active = value["activeSignature"].as_u64().unwrap_or(0);
        Self {
            active: usize::try_from(active).unwrap_or(last).min(last),
            active_parameter: number(&value["activeParameter"]),
            signatures,
        }
    }

    /// The one to show.
    pub fn current(&self) -> Option<&Signature> {
        self.signatures.get(self.active)
    }

    /// The one being typed.
    pub fn current_parameter(&self) -> Option<&Parameter> {
        let signature = self.current()?;
        signature.parameters.get(signature.active_parameter.or(self.active_parameter)?)
    }

    /// `2/3`, where there are several.
    pub fn counter(&self) -> Option<String> {
        let count = self.signatures.len();
        (count > 1).then(|| format!("{}/{count}", self.active + 1))
    }
}

impl Signature {
    fn read(value: &Value) -> Option<Self> {
        let label = string(&value["label"])?;
        let mut from = 0;
        let mut parameters = Vec::new();
        for parameter in list(&value["parameters"]) {
            let place = place_in(&label, &parameter["label"], from);
            from = place.as_ref().map_or(from, |place| place.end);
            let documentation = markdown(&parameter["documentation"]);
            parameters.push(Parameter { place, documentation });
        }
        Some(Self {
            documentation: markdown(&value["documentation"]),
            parameters,
            active_parameter: number(&value["activeParameter"]),
            label,
        })
    }
}

/// A parameter in its signature's label: said by its text, looked for after
/// the parameter before it (in `f(a: Int, b: Int)` the second `Int` is b's)
/// and then anywhere; or by its two ends, in UTF-16 whatever the server counts
/// its columns in.
fn place_in(label: &str, said: &Value, from: usize) -> Option<Selection> {
    if let Some(text) = said.as_str().filter(|text| !text.is_empty()) {
        let after = label[from..].find(text).map(|at| from + at);
        let start = after.or_else(|| label.find(text))?;
        return Some(start..start + text.len());
    }
    let [start, end] = said.as_array()?.as_slice() else { return None };
    let (start, end) = (number(start)?, number(end)?);
    let ends = label.char_indices().map(|(at, _)| at).chain([label.len()]);
    let mut units = 0;
    let mut place = (None, None);
    for (at, letter) in ends.zip(label.chars().map(Some).chain([None])) {
        if units == start {
            place.0 = Some(at);
        }
        if units == end {
            place.1 = Some(at);
        }
        units += letter.map_or(0, char::len_utf16);
    }
    Some(place.0?..place.1?).filter(|place| place.start <= place.end)
}

/// One of a text's functions, types, sections.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Symbol {
    pub name: String,
    /// The protocol's `SymbolKind`: 5 a class, 6 a method, 12 a function, 23 a
    /// struct.
    pub kind: u8,
    pub detail: Option<String>,
    /// All of it.
    pub range: Selection,
    /// Its name: where to put the caret.
    pub name_range: Selection,
    /// How deep it is in others.
    pub depth: usize,
}

impl Symbol {
    /// All of a text's, each before what is in it; those of a server that
    /// doesn't say what is in what in the text's order.
    pub(crate) fn read_all(value: &Value, about: &About) -> Vec<Self> {
        let mut symbols = Vec::new();
        let mut has_depth = false;
        Self::gather(value, about, 0, &mut symbols, &mut has_depth);
        if !has_depth {
            symbols.sort_by_key(|symbol| symbol.range.start);
        }
        symbols
    }

    fn gather(
        value: &Value,
        about: &About,
        depth: usize,
        into: &mut Vec<Self>,
        has_depth: &mut bool,
    ) {
        for symbol in list(value) {
            let (Some(name), Some(kind)) = (string(&symbol["name"]), kind(&symbol["kind"])) else {
                continue;
            };
            if let Some(range) = about.bytes(&symbol["range"]) {
                *has_depth = true;
                let name_range = about.bytes(&symbol["selectionRange"]);
                into.push(Self {
                    name,
                    kind,
                    detail: string(&symbol["detail"]),
                    name_range: name_range.unwrap_or_else(|| range.clone()),
                    range,
                    depth,
                });
                Self::gather(&symbol["children"], about, depth + 1, into, has_depth);
            } else if let Some(range) = about.bytes(&symbol["location"]["range"]) {
                let name_range = range.clone();
                into.push(Self { name, kind, detail: None, range, name_range, depth: 0 });
            }
        }
    }
}

/// Lines that can be folded away: all but the first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fold {
    pub first_line: usize,
    pub last_line: usize,
    /// `comment`, `imports` or `region`.
    pub kind: Option<String>,
}

impl Fold {
    pub(crate) fn read_all(value: &Value) -> Vec<Self> {
        let fold = |value: &Value| {
            Some(Self {
                first_line: number(&value["startLine"])?,
                last_line: number(&value["endLine"])?,
                kind: string(&value["kind"]),
            })
        };
        list(value).filter_map(fold).collect()
    }
}

/// A place in a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Location {
    pub path: PathBuf,
    /// As the server said it: its lines are a text's, its columns count what
    /// `encoding` says.
    pub range: Range,
    pub encoding: Encoding,
}

impl Location {
    /// The same in the file's text.
    pub fn bytes(&self, text: &Rope) -> Selection {
        self.encoding.bytes(text, self.range)
    }

    /// One, several, or links to them. What is in no file isn't one.
    pub(crate) fn read_all(value: &Value, encoding: Encoding) -> Vec<Self> {
        let location = |value: &Value| {
            let (uri, range) = match value["targetUri"].as_str() {
                // The name, not all of what it names.
                Some(uri) => (
                    uri,
                    range(&value["targetSelectionRange"])
                        .or_else(|| range(&value["targetRange"]))?,
                ),
                None => (value["uri"].as_str()?, range(&value["range"])?),
            };
            Some(Self { path: uri::path(uri)?, range, encoding })
        };
        match value.as_array() {
            Some(several) => several.iter().filter_map(location).collect(),
            None => location(value).into_iter().collect(),
        }
    }
}

pub(crate) fn range(value: &Value) -> Option<Range> {
    let position = |value: &Value| {
        // Some say -1, and some the largest number there is.
        let number = |value: &Value| {
            let number = value.as_u64().or_else(|| value.as_i64().map(|_| 0))?;
            Some(u32::try_from(number).unwrap_or(u32::MAX))
        };
        Some(Position { line: number(&value["line"])?, character: number(&value["character"])? })
    };
    Some(Range { start: position(&value["start"])?, end: position(&value["end"])? })
}

pub(crate) fn list(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

fn string(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

fn number(value: &Value) -> Option<usize> {
    value.as_u64().and_then(|number| usize::try_from(number).ok())
}

fn kind(value: &Value) -> Option<u8> {
    value.as_u64().and_then(|kind| u8::try_from(kind).ok())
}

/// A text, one with its kind, or code with its language. Nothing if it is
/// empty.
fn markdown(value: &Value) -> Option<String> {
    let text = value.as_str().or(value["value"].as_str()).filter(|text| !text.is_empty())?;
    Some(match value["language"].as_str() {
        Some(language) => format!("```{language}\n{text}\n```"),
        None => text.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const TEXT: &str = "a🎉b\nsecond line\nthird\n";

    fn about<T>(read: impl FnOnce(&About) -> T) -> T {
        read(&About { text: &Rope::from_str(TEXT), encoding: Encoding::Utf16 })
    }

    /// `[line, character, line, character]`.
    fn span([a, b, c, d]: [u32; 4]) -> Value {
        json!({"start": {"line": a, "character": b}, "end": {"line": c, "character": d}})
    }

    #[test]
    fn completions_as_a_list_as_an_object_and_none() {
        let read = |value: Value| about(|about| Completions::read(&value, about));
        let found = read(json!([
            {"label": "Println", "kind": 3, "detail": "func(a ...any)", "insertTextFormat": 2,
             "documentation": {"kind": "markdown", "value": "Println *formats*"},
             "textEdit": {"range": span([0, 1, 0, 3]), "newText": "Println($1)"},
             "sortText": "0001", "filterText": "println",
             "additionalTextEdits": [
                 {"range": span([1, 0, 1, 0]), "newText": "import \"fmt\"\n"}, {"newText": "odd"}]},
            {"label": "plain", "documentation": "Just text", "insertText": "plain()"},
            {"label": "both", "textEdit": {"insert": span([1, 0, 1, 3]),
             "replace": span([1, 0, 1, 6]), "newText": "both"}},
            {"kind": 1},
            {"label": "odd", "kind": "seven", "textEdit": {"newText": "x"}, "documentation": 3},
        ]));
        let labels: Vec<_> = found.items.iter().map(|item| item.label.as_str()).collect();
        assert_eq!(labels, ["Println", "plain", "both", "odd"]);
        assert!(!found.is_incomplete);
        let [first, plain, both, odd] = found.items.as_slice() else { panic!() };
        assert_eq!((first.replaces.clone(), first.text.as_str()), (Some(1..5), "Println($1)"));
        assert!(first.is_snippet && first.kind == Some(3));
        assert_eq!(first.documentation.as_deref(), Some("Println *formats*"));
        assert_eq!(first.also, [Change::new(7..7, "import \"fmt\"\n")]);
        assert_eq!(first.sort_text.as_deref(), Some("0001"));
        assert_eq!(first.filter_text.as_deref(), Some("println"));
        assert_eq!((plain.replaces.clone(), plain.text.as_str()), (None, "plain()"));
        assert_eq!(plain.documentation.as_deref(), Some("Just text"));
        assert_eq!(both.replaces, Some(7..10), "the range that leaves the rest of the word");
        assert_eq!((odd.text.as_str(), odd.kind, &odd.documentation), ("odd", None, &None));

        let cut = read(json!({"isIncomplete": true, "items": [{"label": "a"}]}));
        assert!(cut.is_incomplete && cut.items.len() == 1);
        for none in [json!(null), json!({}), json!([]), json!("x")] {
            assert_eq!(read(none), Completions::default());
        }
    }

    #[test]
    fn hover_in_each_of_its_forms() {
        let read = |contents: Value| {
            let value = json!({"contents": contents, "range": span([1, 0, 1, 6])});
            about(|about| Hover::read(&value, about))
        };
        let words = |contents: Value| read(contents).map(|hover| hover.markdown);
        assert_eq!(read(json!("plain")).unwrap().range, Some(7..13));
        assert_eq!(words(json!("plain")).as_deref(), Some("plain"));
        assert_eq!(
            words(json!({"kind": "markdown", "value": "**bold**"})).as_deref(),
            Some("**bold**")
        );
        let code = json!({"language": "go", "value": "func F()"});
        assert_eq!(words(code.clone()).as_deref(), Some("```go\nfunc F()\n```"));
        assert_eq!(
            words(json!([code, "", {"language": "go", "value": ""}, "Doc."])).as_deref(),
            Some("```go\nfunc F()\n```\n\nDoc.")
        );
        for none in [json!(null), json!(""), json!([]), json!({"kind": "markdown", "value": ""})] {
            assert_eq!(words(none), None);
        }
        assert_eq!(about(|about| Hover::read(&json!(null), about)), None);
    }

    #[test]
    fn signatures_and_the_parameter_being_typed() {
        let help = SignatureHelp::read(&json!({
            "signatures": [
                {"label": "f(a: Int, b: Int)", "documentation": {"kind": "markdown", "value": "F."},
                 "parameters": [{"label": "Int", "documentation": "first"}, {"label": "Int"},
                                {"label": "none"}, {"label": ""}, {}]},
                {"label": "g(é🎉: X, y)", "activeParameter": 1,
                 "parameters": [{"label": [2, 8]}, {"label": [10, 11]}, {"label": [5, 99]},
                                {"label": [3, 4]}, {"label": [6, 2]}, {"label": [1]}]},
                {"no": "label"},
            ],
            "activeSignature": 0, "activeParameter": 1,
        }));
        assert_eq!(help.signatures.len(), 2);
        let place = |signature: usize, parameter: usize| {
            let signature = &help.signatures[signature];
            let place = signature.parameters[parameter].place.clone()?;
            Some((place.start, &signature.label[place]))
        };
        assert_eq!((place(0, 0), place(0, 1)), (Some((5, "Int")), Some((13, "Int"))));
        assert_eq!((place(0, 2), place(0, 3), place(0, 4)), (None, None, None));
        assert_eq!((place(1, 0), place(1, 1)), (Some((2, "é🎉: X")), Some((13, "y"))));
        for odd in 2..6 {
            assert_eq!(place(1, odd), None, "{odd}");
        }
        assert_eq!(help.current().unwrap().documentation.as_deref(), Some("F."));
        assert_eq!(help.current_parameter(), help.signatures[0].parameters.get(1));
        assert_eq!(help.counter().as_deref(), Some("1/2"));
    }

    #[test]
    fn the_active_signature_is_one_there_is() {
        let of = |active: Value, own: Value, shared: Value| {
            SignatureHelp::read(&json!({
                "activeSignature": active, "activeParameter": shared,
                "signatures": [{"label": "a(x)", "parameters": [{"label": "x"}]},
                               {"label": "b(y, z)", "activeParameter": own,
                                "parameters": [{"label": "y"}, {"label": "z"}]}],
            }))
        };
        let place =
            |help: &SignatureHelp| help.current_parameter().and_then(|one| one.place.clone());
        let last = of(json!(9), json!(1), json!(0));
        assert_eq!((last.counter().as_deref(), place(&last)), (Some("2/2"), Some(5..6)));
        assert_eq!(place(&of(json!(1), json!(null), json!(0))), Some(2..3));
        assert_eq!(place(&of(json!(-1), json!(1), json!(0))), Some(2..3));
        assert_eq!(place(&of(json!(null), json!(1), json!(null))), None);
        assert_eq!(place(&of(json!(1), json!(7), json!(0))), None);
        let one = SignatureHelp::read(&json!({"signatures": [{"label": "a()"}]}));
        assert_eq!((one.counter(), one.current().unwrap().label.as_str()), (None, "a()"));
        let none = SignatureHelp::read(&json!(null));
        assert!(none.current().is_none() && none.current_parameter().is_none());
    }

    #[test]
    fn symbols_nested_and_flat() {
        let read = |value: Value| about(|about| Symbol::read_all(&value, about));
        let nested = read(json!([
            {"name": "Server", "kind": 23, "detail": "struct", "range": span([0, 0, 1, 11]),
             "selectionRange": span([1, 0, 1, 6]),
             "children": [{"name": "start", "kind": 6, "range": span([1, 7, 1, 11])}, {"kind": 6}]},
            {"name": "main", "kind": 12, "range": span([2, 0, 2, 5]), "children": null},
        ]));
        let shown: Vec<_> =
            nested.iter().map(|symbol| (symbol.name.as_str(), symbol.kind, symbol.depth)).collect();
        assert_eq!(shown, [("Server", 23, 0), ("start", 6, 1), ("main", 12, 0)]);
        assert_eq!((nested[0].range.clone(), nested[0].name_range.clone()), (0..18, 7..13));
        assert_eq!(nested[1].name_range, nested[1].range);
        let flat = |name: &str, line: u32| {
            json!({"name": name, "kind": 12,
                   "location": {"uri": "file:///a.py", "range": span([line, 0, line, 2])}})
        };
        let names = read(json!([flat("late", 2), flat("early", 1), {"name": "x", "kind": 1}]));
        assert_eq!(
            names.iter().map(|one| one.name.as_str()).collect::<Vec<_>>(),
            ["early", "late"]
        );
        assert!(read(json!(null)).is_empty());
    }

    #[test]
    fn places_and_links_to_them() {
        let read = |value: Value| Location::read_all(&value, Encoding::Utf8);
        let root = if cfg!(windows) { "file:///C:" } else { "file://" };
        let uri = |path: &str| format!("{root}{path}");
        let one = json!({"uri": uri("/a.go"), "range": span([1, 2, 1, 5])});
        assert_eq!(read(one.clone()).len(), 1);
        let several = read(json!([
            one,
            {"targetUri": uri("/b%20c.go"), "targetRange": span([0, 0, 9, 0]),
             "targetSelectionRange": span([1, 0, 1, 6])},
            {"targetUri": uri("/d.go"), "targetRange": span([4, 0, 5, 0])},
            {"uri": "jdt://contents/x", "range": span([0, 0, 0, 0])},
            {"uri": uri("/e.go")},
        ]));
        let shown: Vec<_> = several
            .iter()
            .map(|place| {
                (place.path.file_name().unwrap().to_str().unwrap(), place.range.start.line)
            })
            .collect();
        assert_eq!(shown, [("a.go", 1), ("b c.go", 1), ("d.go", 4)]);
        assert_eq!(several[1].bytes(&Rope::from_str(TEXT)), 7..13);
        assert!(read(json!(null)).is_empty() && read(json!([])).is_empty());
    }

    #[test]
    fn diagnostics_with_codes_of_both_kinds() {
        let read = |value: Value| about(|about| Diagnostic::read(&value, about));
        let whole = read(json!({"range": span([1, 0, 1, 6]), "severity": 2, "code": 2304,
            "message": "unused", "source": "ts", "tags": [1]}))
        .unwrap();
        assert_eq!((whole.range, whole.severity), (7..13, Severity::Warning));
        assert_eq!((whole.code.as_deref(), whole.source.as_deref()), (Some("2304"), Some("ts")));
        let least = read(json!({"range": span([0, 0, 0, 99]), "code": "E0", "severity": 9}));
        let least = least.unwrap();
        assert_eq!((least.range, least.severity), (0..6, Severity::Error));
        assert_eq!((least.message.as_str(), least.code.as_deref()), ("", Some("E0")));
        assert_eq!(read(json!({"message": "nowhere"})), None);
        assert!(Severity::Error < Severity::Hint);
    }

    #[test]
    fn numbers_no_text_has() {
        let odd = json!({"start": {"line": -1, "character": -5},
                         "end": {"line": 4_294_967_296_u64, "character": 9_999_999_999_u64}});
        assert_eq!(about(|about| about.bytes(&odd)), Some(0..TEXT.len()));
        assert_eq!(range(&json!({"start": {"line": 1.5, "character": 0}})), None);
        assert_eq!(range(&json!({"start": {"line": 1, "character": 0}})), None);
    }

    #[test]
    fn folds_are_lines() {
        let folds = Fold::read_all(&json!([
            {"startLine": 1, "startCharacter": 4, "endLine": 5, "kind": "imports"},
            {"startLine": 7}, {"startLine": 7, "endLine": 9}]));
        assert_eq!(folds.len(), 2);
        assert_eq!((folds[0].last_line, folds[0].kind.as_deref()), (5, Some("imports")));
    }
}
