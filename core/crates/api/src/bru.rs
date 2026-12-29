//! A Bruno file (`.bru`, Swift's `BruFile`): blocks — `name { … }`, or
//! `name [ … ]` for a list — and whatever lies between them, kept as it was
//! written. Read and written back with nothing changed, it is the same
//! bytes; a change rewrites only the block it is in, the way Bruno's own
//! writer lays a block out, so the checkout's diff shows the edit alone.

/// A piece of the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Segment {
    /// Text between blocks, as written: blank lines, mostly.
    Gap(String),
    Block(Block),
}

/// One block.
#[derive(Clone, Debug)]
pub struct Block {
    pub name: String,
    pub content: Content,
    /// The block as it was read; `None` once changed, when it is written anew.
    source: Option<String>,
}

impl PartialEq for Block {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name && self.content == other.content && self.source == other.source
    }
}

impl Eq for Block {}

/// What a block holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Content {
    Dictionary(Vec<Pair>),
    Text(String),
    List(Vec<String>),
}

/// `key: value` in a dictionary block; `~key` is there but switched off.
#[derive(Clone, Debug)]
pub struct Pair {
    pub key: String,
    pub value: String,
    pub enabled: bool,
    /// Written in triple quotes even on one line, as Bruno writes a gRPC
    /// message's content: how it is written, not what it is, so left out of
    /// equality.
    pub multiline: bool,
}

impl PartialEq for Pair {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key && self.value == other.value && self.enabled == other.enabled
    }
}

impl Eq for Pair {}

impl Pair {
    pub fn new(key: impl Into<String>, value: impl Into<String>) -> Pair {
        Pair { key: key.into(), value: value.into(), enabled: true, multiline: false }
    }

    /// A line of a dictionary block, its indent already gone.
    pub fn parse(line: &str) -> Option<Pair> {
        let enabled = !line.starts_with('~');
        let rest = if enabled { line } else { &line[1..] };
        let (key, rest) = match quoted_key(rest) {
            Some((key, rest)) => {
                let colon = rest.find(':')?;
                (key, &rest[colon + 1..])
            }
            None => {
                let colon = rest.find(':')?;
                (trim_spaces(&rest[..colon]).to_owned(), &rest[colon + 1..])
            }
        };
        Some(Pair { key, value: trim_spaces(rest).to_owned(), enabled, multiline: false })
    }

    /// As Bruno writes it.
    pub fn written(&self) -> String {
        let key = &self.key;
        let needs_quotes = key.contains(':')
            || key.starts_with('~')
            || key.contains('"')
            || key != trim_spaces(key);
        let shown =
            if needs_quotes { format!("\"{}\"", key.replace('"', "\\\"")) } else { key.clone() };
        let name = format!("{}{shown}", if self.enabled { "" } else { "~" });
        if !self.value.contains('\n') && !self.multiline {
            return if self.value.is_empty() {
                format!("{name}: ")
            } else {
                format!("{name}: {}", self.value)
            };
        }
        let lines: Vec<String> = self.value.split('\n').map(|line| format!("    {line}")).collect();
        format!("{name}: '''\n{}\n  '''", lines.join("\n"))
    }
}

/// `"a: \"b\""` and what follows it: a quoted key may hold a colon, and a
/// quote behind a backslash, or end in a backslash, which Bruno leaves.
fn quoted_key(text: &str) -> Option<(String, &str)> {
    if !text.starts_with('"') {
        return None;
    }
    quoted_key_with(text, true).or_else(|| quoted_key_with(text, false))
}

fn quoted_key_with(text: &str, escapes: bool) -> Option<(String, &str)> {
    let mut key = String::new();
    let mut chars = text.char_indices().skip(1).peekable();
    while let Some((at, c)) = chars.next() {
        if c == '"' {
            let rest = &text[at + 1..];
            return rest.trim_start_matches([' ', '\t']).starts_with(':').then_some((key, rest));
        }
        if escapes && c == '\\' && chars.peek().is_some_and(|(_, next)| *next == '"') {
            chars.next();
            key.push('"');
        } else {
            key.push(c);
        }
    }
    None
}

impl Block {
    pub fn new(name: impl Into<String>, content: Content) -> Block {
        Block { name: name.into(), content, source: None }
    }

    /// The block as it was read, if it hasn't changed.
    pub fn source(&self) -> Option<&str> {
        self.source.as_deref()
    }

    /// As Bruno's writer lays it out: two spaces in, the closer at the start
    /// of its line.
    pub fn written(&self) -> String {
        let name = &self.name;
        match &self.content {
            Content::Dictionary(pairs) => {
                let body: String =
                    pairs.iter().map(|pair| format!("  {}\n", pair.written())).collect();
                format!("{name} {{\n{body}}}\n")
            }
            Content::Text(text) => {
                // Every line indented, empty ones too: Bruno's indentString.
                let body = match text.is_empty() {
                    true => String::new(),
                    false => format!(
                        "{}\n",
                        text.split('\n')
                            .map(|line| format!("  {line}"))
                            .collect::<Vec<_>>()
                            .join("\n")
                    ),
                };
                format!("{name} {{\n{body}}}\n")
            }
            Content::List(items) => {
                let body =
                    items.iter().map(|item| format!("  {item}")).collect::<Vec<_>>().join(",\n");
                format!("{name} [\n{body}{}]\n", if items.is_empty() { "" } else { "\n" })
            }
        }
    }
}

/// A Bruno file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BruFile {
    segments: Vec<Segment>,
    /// `\r\n` for a file written on Windows: a block rewritten here keeps the
    /// file's line ending rather than mixing two.
    line_ending: &'static str,
}

/// The order Bruno's writer emits blocks in; unknown names go last.
pub const ORDER: &[&str] = &[
    "meta",
    "get",
    "post",
    "put",
    "patch",
    "delete",
    "options",
    "head",
    "connect",
    "trace",
    "http",
    "graphql",
    "grpc",
    "ws",
    "params:query",
    "params:path",
    "headers",
    "metadata",
    "auth",
    "auth:awsv4",
    "auth:basic",
    "auth:bearer",
    "auth:digest",
    "auth:ntlm",
    "auth:oauth2",
    "auth:wsse",
    "auth:apikey",
    "body",
    "body:json",
    "body:text",
    "body:xml",
    "body:sparql",
    "body:form-urlencoded",
    "body:multipart-form",
    "body:file",
    "body:graphql",
    "body:graphql:vars",
    "body:grpc",
    "body:ws",
    "vars",
    "vars:secret",
    "vars:pre-request",
    "vars:post-response",
    "assert",
    "script:pre-request",
    "script:post-response",
    "tests",
    "settings",
    "docs",
    "example",
];

fn rank(name: &str) -> usize {
    ORDER.iter().position(|it| *it == name).unwrap_or(ORDER.len())
}

/// Blocks whose content is text, written indented by two spaces; every
/// other `{ }` block holds `key: value` lines.
pub fn is_text_block(name: &str) -> bool {
    (name.starts_with("body:") && !["body:form-urlencoded", "body:multipart-form", "body:file", "body:grpc", "body:ws"].contains(&name))
        || name.starts_with("script:")
        || name == "tests"
        || name == "docs"
        // An example's body is a grammar of its own, read elsewhere.
        || name == "example"
}

/// Spaces and tabs, as Foundation's `.whitespaces`.
fn is_space(c: char) -> bool {
    c == '\t' || (c.is_whitespace() && !is_newline(c))
}

fn is_newline(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

fn trim_spaces(text: &str) -> &str {
    text.trim_matches(is_space)
}

/// An empty file, its lines ended as Bruno ends them: a derived default
/// had none, and wrote a block on one line (`meta {  name: x}`).
impl Default for BruFile {
    fn default() -> Self {
        BruFile::new()
    }
}

impl BruFile {
    pub fn new() -> BruFile {
        BruFile { segments: Vec::new(), line_ending: "\n" }
    }

    pub fn parse(text: &str) -> BruFile {
        BruFile {
            segments: parse(text),
            line_ending: if text.contains("\r\n") { "\r\n" } else { "\n" },
        }
    }

    pub fn segments(&self) -> &[Segment] {
        &self.segments
    }

    pub fn line_ending(&self) -> &'static str {
        self.line_ending
    }

    /// The file's text: untouched blocks as they were read, changed ones as
    /// Bruno writes them.
    pub fn text(&self) -> String {
        let crlf = |text: &str| {
            if self.line_ending == "\n" {
                text.to_owned()
            } else {
                text.replace('\n', self.line_ending)
            }
        };
        self.segments
            .iter()
            .map(|segment| match segment {
                Segment::Gap(text) if self.line_ending == "\n" || text.contains('\r') => {
                    text.clone()
                }
                Segment::Gap(text) => crlf(text),
                Segment::Block(block) => {
                    block.source.clone().unwrap_or_else(|| crlf(&block.written()))
                }
            })
            .collect()
    }

    pub fn blocks(&self) -> impl Iterator<Item = &Block> {
        self.segments.iter().filter_map(|segment| match segment {
            Segment::Block(block) => Some(block),
            Segment::Gap(_) => None,
        })
    }

    pub fn block(&self, name: &str) -> Option<&Block> {
        self.blocks().find(|block| block.name == name)
    }

    /// A dictionary block's pairs, in their order; none when missing or not one.
    pub fn pairs(&self, name: &str) -> Vec<Pair> {
        match self.block(name).map(|block| &block.content) {
            Some(Content::Dictionary(pairs)) => pairs.clone(),
            _ => Vec::new(),
        }
    }

    /// The first enabled value of `key` in a dictionary block.
    pub fn value(&self, key: &str, name: &str) -> Option<String> {
        self.pairs(name)
            .into_iter()
            .find(|pair| pair.key == key && pair.enabled)
            .map(|pair| pair.value)
    }

    pub fn text_block(&self, name: &str) -> Option<&str> {
        match self.block(name).map(|block| &block.content) {
            Some(Content::Text(text)) => Some(text),
            _ => None,
        }
    }

    pub fn list(&self, name: &str) -> Vec<String> {
        match self.block(name).map(|block| &block.content) {
            Some(Content::List(items)) => items.clone(),
            _ => Vec::new(),
        }
    }

    /// Replaces a dictionary block's pairs; none removes the block unless
    /// `keep_empty` (a method block always stays).
    pub fn set_pairs(&mut self, name: &str, pairs: Vec<Pair>, keep_empty: bool) {
        if pairs.is_empty() && !keep_empty {
            return self.remove(name);
        }
        self.set(Block::new(name, Content::Dictionary(pairs)));
    }

    /// Sets `key` in a dictionary block, where it was or at its end.
    pub fn set_value(&mut self, value: &str, key: &str, name: &str) {
        let mut pairs = self.pairs(name);
        match pairs.iter_mut().find(|pair| pair.key == key) {
            Some(pair) => {
                if pair.value == value && pair.enabled {
                    return;
                }
                pair.value = value.to_owned();
                pair.enabled = true;
            }
            None => pairs.push(Pair::new(key, value)),
        }
        self.set_pairs(name, pairs, true);
    }

    pub fn remove_value(&mut self, key: &str, name: &str) {
        let pairs = self.pairs(name);
        if !pairs.iter().any(|pair| pair.key == key) {
            return;
        }
        self.set_pairs(name, pairs.into_iter().filter(|pair| pair.key != key).collect(), true);
    }

    /// Replaces a text block (a body, a script, the docs); `None` removes it.
    pub fn set_text(&mut self, name: &str, text: Option<&str>) {
        match text {
            None => self.remove(name),
            Some(text) => self.set(Block::new(name, Content::Text(text.to_owned()))),
        }
    }

    pub fn set_list(&mut self, name: &str, items: Vec<String>) {
        if items.is_empty() {
            return self.remove(name);
        }
        self.set(Block::new(name, Content::List(items)));
    }

    /// The block named `old` is called `new` now, its content kept: a
    /// request's method changing, `get {` to `post {`.
    pub fn rename(&mut self, old: &str, new: &str) {
        if old == new {
            return;
        }
        let Some(index) = self.index_of(old) else { return };
        let Segment::Block(mut block) = self.segments[index].clone() else { return };
        self.remove(new);
        block.name = new.to_owned();
        block.source = None;
        let at = self.index_of(old).unwrap_or(index);
        self.segments[at] = Segment::Block(block);
    }

    pub fn remove(&mut self, name: &str) {
        let Some(index) = self.index_of(name) else { return };
        self.segments.remove(index);
        // The blank line that kept it apart goes with it: the one before, or
        // for the first block the one after.
        let blank = |segments: &[Segment], at: usize| matches!(segments.get(at), Some(Segment::Gap(gap)) if gap.chars().all(is_newline));
        if index > 0 && blank(&self.segments, index - 1) {
            self.segments.remove(index - 1);
        } else if index == 0 && blank(&self.segments, 0) {
            self.segments.remove(0);
        }
    }

    /// In place if the file has the block; else where Bruno's writer puts it.
    fn set(&mut self, block: Block) {
        if let Some(index) = self.index_of(&block.name)
            && let Segment::Block(old) = &self.segments[index]
        {
            if old.content == block.content {
                return;
            }
            self.segments[index] = Segment::Block(block);
            return;
        }
        let rank = rank(&block.name);
        let insert_at = self
            .segments
            .iter()
            .position(|segment| matches!(segment, Segment::Block(other) if self::rank(&other.name) > rank))
            .unwrap_or(self.segments.len());
        // Blocks are one blank line apart, as Bruno writes them.
        if insert_at == self.segments.len() {
            let text = self.text();
            if !self.segments.is_empty() && !text.ends_with("\n\n") {
                self.segments.push(Segment::Gap(
                    if text.ends_with('\n') { "\n" } else { "\n\n" }.to_owned(),
                ));
            }
            self.segments.push(Segment::Block(block));
        } else {
            self.segments.splice(
                insert_at..insert_at,
                [Segment::Block(block), Segment::Gap("\n".to_owned())],
            );
        }
    }

    /// Every block of a name (`body:grpc`, one a message), in the file's order.
    pub fn blocks_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Block> {
        self.blocks().filter(move |block| block.name == name)
    }

    /// Replaces every block of a name with these dictionaries, in order,
    /// where the first was (else where Bruno puts it); one unchanged keeps its bytes.
    pub fn set_blocks(&mut self, name: &str, dictionaries: Vec<Vec<Pair>>) {
        let old: Vec<Block> = self.blocks_named(name).cloned().collect();
        let wanted: Vec<Content> =
            dictionaries.iter().map(|pairs| Content::Dictionary(pairs.clone())).collect();
        if old.iter().map(|block| &block.content).eq(wanted.iter()) {
            return;
        }
        let first = self.index_of(name);
        while self.index_of(name).is_some() {
            self.remove(name);
        }
        if dictionaries.is_empty() {
            return;
        }
        let mut made: Vec<Block> = wanted
            .into_iter()
            .enumerate()
            .map(|(offset, content)| match old.get(offset) {
                Some(block) if block.content == content => block.clone(),
                _ => Block::new(name, content),
            })
            .collect();
        if let Some(first) = first.filter(|first| *first <= self.segments.len()) {
            let insertion: Vec<Segment> = made
                .into_iter()
                .flat_map(|block| [Segment::Block(block), Segment::Gap("\n".to_owned())])
                .collect();
            let at = first.min(self.segments.len());
            self.segments.splice(at..at, insertion);
            return;
        }
        self.set(made.remove(0));
        let Some(mut at) = self.index_of(name) else { return };
        for block in made {
            self.segments
                .splice(at + 1..at + 1, [Segment::Gap("\n".to_owned()), Segment::Block(block)]);
            at += 2;
        }
    }

    /// Adds a block after the last of its name (a file may hold several
    /// `example` blocks), else where Bruno's writer puts it.
    pub fn append(&mut self, block: Block) {
        let last = self.segments.iter().rposition(
            |segment| matches!(segment, Segment::Block(other) if other.name == block.name),
        );
        match last {
            Some(last) => {
                self.segments.splice(
                    last + 1..last + 1,
                    [Segment::Gap("\n".to_owned()), Segment::Block(block)],
                );
            }
            None => self.set(block),
        }
    }

    fn index_of(&self, name: &str) -> Option<usize> {
        self.segments
            .iter()
            .position(|segment| matches!(segment, Segment::Block(block) if block.name == name))
    }
}

fn parse(text: &str) -> Vec<Segment> {
    let mut segments = Vec::new();
    let mut gap = String::new();
    let mut lines: Vec<&str> = text.split('\n').collect();
    // "a\n" splits into ["a", ""]: the last is no line. A file without a
    // final newline keeps its last line, and gets none written after it.
    let ends_in_newline = lines.last() == Some(&"");
    if ends_in_newline {
        lines.pop();
    }
    let newline_after =
        |line: usize| if line + 1 == lines.len() && !ends_in_newline { "" } else { "\n" };
    let mut index = 0;
    while index < lines.len() {
        let line = lines[index];
        if let Some((name, closer)) = opening(line) {
            // The block runs to its closer at the start of a line.
            let mut end = index + 1;
            while end < lines.len() && (lines[end].trim() != closer || lines[end].starts_with(' '))
            {
                end += 1;
            }
            if end < lines.len() {
                if !gap.is_empty() {
                    segments.push(Segment::Gap(std::mem::take(&mut gap)));
                }
                // A CRLF file's lines end in "\r": the content goes without it, the source with it.
                let body: Vec<&str> = lines[index + 1..end]
                    .iter()
                    .map(|line| line.strip_suffix('\r').unwrap_or(line))
                    .collect();
                let source = format!("{}{}", lines[index..=end].join("\n"), newline_after(end));
                segments.push(Segment::Block(Block {
                    content: content(&name, closer, &body),
                    name,
                    source: Some(source),
                }));
                index = end + 1;
                continue;
            }
        }
        gap.push_str(line);
        gap.push_str(newline_after(index));
        index += 1;
    }
    if !gap.is_empty() {
        segments.push(Segment::Gap(gap));
    }
    segments
}

/// `name {` or `name [` on a line of its own.
fn opening(line: &str) -> Option<(String, &'static str)> {
    let trimmed = line.trim();
    if line.starts_with(' ') {
        return None;
    }
    let closer = match trimmed.chars().last()? {
        '{' => "}",
        '[' => "]",
        _ => return None,
    };
    let name = trim_spaces(&trimmed[..trimmed.len() - 1]);
    let fits = |c: char| c.is_alphabetic() || c.is_numeric() || c == ':' || c == '-' || c == '_';
    (!name.is_empty() && name.chars().all(fits)).then(|| (name.to_owned(), closer))
}

fn content(name: &str, closer: &str, lines: &[&str]) -> Content {
    if closer == "]" {
        return Content::List(
            lines
                .iter()
                .flat_map(|line| line.split(','))
                .map(|item| trim_spaces(item).to_owned())
                .filter(|item| !item.is_empty())
                .collect(),
        );
    }
    if is_text_block(name) {
        return Content::Text(
            lines
                .iter()
                .map(|line| line.strip_prefix("  ").unwrap_or(line))
                .collect::<Vec<_>>()
                .join("\n"),
        );
    }
    Content::Dictionary(pairs(lines))
}

fn pairs(lines: &[&str]) -> Vec<Pair> {
    let mut pairs = Vec::new();
    let mut index = 0;
    while index < lines.len() {
        let line = trim_spaces(lines[index]);
        index += 1;
        if line.is_empty() {
            continue;
        }
        let Some(mut pair) = Pair::parse(line) else { continue };
        // key: ''' … ''' — a value over several lines, indented four.
        if pair.value == "'''" {
            let mut value = Vec::new();
            while index < lines.len() && trim_spaces(lines[index]) != "'''" {
                let line = lines[index];
                value.push(
                    line.strip_prefix("    ")
                        .map_or_else(|| trim_spaces(line).to_owned(), str::to_owned),
                );
                index += 1;
            }
            index += 1;
            pair.value = value.join("\n");
            pair.multiline = true;
        }
        pairs.push(pair);
    }
    pairs
}
