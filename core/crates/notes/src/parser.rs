//! What a note says, as Obsidian reads it: its properties, links and embeds,
//! tags, headings, tasks and blocks, each with its place in the text.
//!
//! Places are ranges of bytes, as `overterm-text` counts, always between
//! characters. One pass over the lines; what is in code is left alone.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use crate::code::{self, Fences};
use crate::names;
use crate::yaml::{self, Value};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Note {
    pub front_matter: Option<FrontMatter>,
    /// As they are written, in their order; none when they aren't YAML.
    pub properties: Vec<(String, Value)>,
    /// In their order in the text, those in properties too.
    pub links: Vec<Link>,
    /// The properties' first.
    pub tags: Vec<Tag>,
    pub headings: Vec<Heading>,
    pub tasks: Vec<Task>,
    pub blocks: Vec<Block>,
    pub aliases: Vec<String>,
    /// Fenced blocks and code between backticks, which hold none of these.
    pub code: Vec<Range<usize>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrontMatter {
    /// From the text's start through the line that closes it.
    pub range: Range<usize>,
    /// What is between its two lines.
    pub yaml: Range<usize>,
    /// Whether that is names with values. When it isn't, as in a template
    /// whose `{{date}}` is no YAML, the note has no properties.
    pub is_readable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    /// What it points at, as written: `Folder/Note`, `Note.md`, `image.png`.
    /// Nothing for `[[#Heading]]`, which is in the note itself.
    pub target: String,
    /// `#Heading`, without its `#`.
    pub heading: Option<String>,
    /// `#^block`, without its `#^`.
    pub block: Option<String>,
    pub alias: Option<String>,
    /// `![[…]]` or `![](…)`: shown in place, not linked to.
    pub is_embed: bool,
    /// `[text](path.md)`, not `[[…]]`.
    pub is_markdown: bool,
    /// In the note's front matter.
    pub is_property: bool,
    pub range: Range<usize>,
    /// Where the target is written: what a rename writes again.
    pub target_range: Range<usize>,
    /// Its line, from 0, and what that line says: a backlink needs no file.
    pub line: usize,
    pub context: Arc<str>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tag {
    /// Without its `#`: `project/overterm`.
    pub name: String,
    /// None for one in the properties.
    pub range: Option<Range<usize>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heading {
    pub level: usize,
    pub text: String,
    pub line: usize,
    /// Its line, with the line's end.
    pub range: Range<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Task {
    pub text: String,
    /// What is between the brackets: a space, `x`, `/`, `-`…
    pub status: char,
    pub line: usize,
    /// The status alone, to tick it in place.
    pub status_range: Range<usize>,
}

impl Task {
    pub fn is_done(&self) -> bool {
        matches!(self.status, 'x' | 'X')
    }
}

/// A block that can be linked to, `^id`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub id: String,
    pub line: usize,
}

impl Note {
    pub fn property(&self, name: &str) -> Option<&Value> {
        self.properties.iter().find(|(key, _)| key == name).map(|(_, value)| value)
    }

    /// Every tag once, whatever its case, spelled as it first is.
    pub fn all_tags(&self) -> Vec<&str> {
        let mut seen = std::collections::HashSet::new();
        let names = self.tags.iter().map(|tag| tag.name.as_str());
        names.filter(|name| seen.insert(names::key(name))).collect()
    }

    /// The first heading of the first level.
    pub fn title(&self) -> Option<&str> {
        self.headings.iter().find(|heading| heading.level == 1).map(|heading| &*heading.text)
    }

    /// The line of a link's `Heading`, `Heading#Under it` or `^block`: a
    /// heading by its text, case aside; else by its words, since a link can't
    /// hold every sign.
    pub fn line_of(&self, anchor: &str) -> Option<usize> {
        let wanted = anchor.split('#').rfind(|part| !part.is_empty())?.trim();
        if let Some(id) = wanted.strip_prefix('^') {
            return self.blocks.iter().find(|block| block.id == id).map(|block| block.line);
        }
        let by = |said: fn(&str) -> String| {
            let wanted = said(wanted);
            let mut headings = self.headings.iter().filter(|_| !wanted.is_empty());
            headings.find(|it| said(&it.text) == wanted).map(|it| it.line)
        };
        by(names::key).or_else(|| by(heading_words))
    }

    /// The link that `at` is in: the one under the pointer or the caret.
    pub fn link_at(&self, at: usize) -> Option<&Link> {
        self.links.iter().find(|link| link.range.contains(&at))
    }

    pub fn is_code(&self, at: usize) -> bool {
        holds(&self.code, at)
    }
}

/// A heading's words alone: signs count as spaces, and spaces as one.
fn heading_words(text: &str) -> String {
    let key = names::key(text);
    let is_sign = |char: char| {
        char.is_whitespace() || (char.is_ascii_punctuation() && !matches!(char, '\'' | '-' | '_'))
    };
    key.split(is_sign).filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ")
}

/// How a link names a heading: without the signs that would end the link or
/// begin another part of it.
pub fn anchor(heading: &str) -> String {
    let mut text = heading.replace([':', '#', '|', '^', '\\'], " ");
    for sign in ["%%", "[[", "]]"] {
        text = text.replace(sign, " ");
    }
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether `at` is in one of `ranges`, which are in order.
fn holds(ranges: &[Range<usize>], at: usize) -> bool {
    let next = ranges.partition_point(|range| range.end <= at);
    ranges.get(next).is_some_and(|range| range.contains(&at))
}

pub fn parse(text: &str) -> Note {
    let mut parser =
        Parser { text, note: Note::default(), line: 0, fences: Fences::default(), block: None };
    let start = parser.front_matter();
    let mut at = start;
    while at < text.len() {
        let end = text[at..].find('\n').map_or(text.len(), |length| at + length + 1);
        parser.read_line(at..end);
        at = end;
        parser.line += 1;
    }
    parser.note.code.extend(parser.block.take().map(|start| start..text.len()));
    parser.note
}

/// `---` on the first line, to the next `---` or `...`; one that is never
/// closed is text. What is between the two, and where the body starts.
pub(crate) fn front_matter(text: &str) -> Option<(Range<usize>, usize)> {
    let first = text.strip_prefix("---")?;
    let start = match first.as_bytes() {
        [b'\n', ..] => 4,
        [b'\r', b'\n', ..] => 5,
        _ => return None,
    };
    let mut at = start;
    loop {
        let end = text[at..].find('\n').map_or(text.len(), |length| at + length + 1);
        let line = text[at..end].trim_end_matches(['\n', '\r']).trim_end_matches([' ', '\t']);
        if line == "---" || line == "..." {
            return Some((start..at, end));
        }
        if end == text.len() {
            return None;
        }
        at = end;
    }
}

struct Parser<'a> {
    text: &'a str,
    note: Note,
    line: usize,
    fences: Fences,
    /// Where the block being read starts.
    block: Option<usize>,
}

impl Parser<'_> {
    /// Reads the properties. Returns where the body starts.
    fn front_matter(&mut self) -> usize {
        let text = self.text;
        let Some((yaml, end)) = front_matter(text) else { return 0 };
        let read = yaml::parse(&text[yaml.clone()]);
        let is_readable = matches!(read, Ok(Value::Map(_) | Value::Null));
        if let Ok(Value::Map(properties)) = read {
            self.note.properties = properties;
            self.property_names();
            self.property_links(yaml.clone());
        }
        self.note.front_matter = Some(FrontMatter { range: 0..end, yaml, is_readable });
        self.line = text[..end].matches('\n').count();
        end
    }

    fn property_names(&mut self) {
        let named = |names: [&str; 2]| {
            let of = |name: &&str| {
                let mut all = self.note.properties.iter();
                let found = all.find(|(key, _)| key.eq_ignore_ascii_case(name));
                found.map(|(_, value)| value.strings()).unwrap_or_default()
            };
            names.iter().flat_map(of).collect::<Vec<_>>()
        };
        let (tags, aliases) = (named(["tags", "tag"]), named(["aliases", "alias"]));
        self.note.aliases = aliases;
        self.note.tags = tags
            .into_iter()
            .map(|tag| tag.strip_prefix('#').map(str::to_owned).unwrap_or(tag))
            .filter(|tag| !tag.is_empty())
            .map(|name| Tag { name, range: None })
            .collect();
    }

    /// Links in a property's text. `[[Plan]]` without quotes is YAML's list
    /// in a list, and no link.
    fn property_links(&mut self, yaml: Range<usize>) {
        let mut at = yaml.start;
        for (offset, line) in self.text[yaml].split_inclusive('\n').enumerate() {
            let mut from = 0;
            while let Some(found) = line[from..].find("[[") {
                let start = from + found;
                from = start + 2;
                let before = line[..start].trim_end_matches('!').trim_end();
                if before.is_empty() || before.ends_with([':', '-', '[', ',']) {
                    continue;
                }
                if let Some(link) = wikilink(self.text, at + start, at + line.len()) {
                    from = link.range.end - at;
                    let said = |text: String| match quote_open(&line[..start]) {
                        Some('\'') => text.replace("''", "'"),
                        Some(_) => text.replace("\\\"", "\"").replace("\\\\", "\\"),
                        None => text,
                    };
                    self.note.links.push(Link {
                        target: said(link.target),
                        heading: link.heading.map(said),
                        alias: link.alias.map(said),
                        is_property: true,
                        line: offset + 1,
                        context: context(line),
                        ..link
                    });
                }
            }
            at += line.len();
        }
    }

    fn read_line(&mut self, range: Range<usize>) {
        let line = self.text[range.clone()].trim_end_matches(['\n', '\r']);
        if self.is_fenced(&range, line) {
            return;
        }
        if let Some((level, text)) = heading(line) {
            let text = text.to_owned();
            self.note.headings.push(Heading { level, text, line: self.line, range: range.clone() });
        }
        if let Some((at, status, text)) = task(line) {
            let start = range.start + at;
            self.note.tasks.push(Task {
                text: text.to_owned(),
                status,
                line: self.line,
                status_range: start..start + status.len_utf8(),
            });
        }
        if let Some(id) = block(line) {
            self.note.blocks.push(Block { id: id.to_owned(), line: self.line });
        }
        let spans = spans(line);
        self.inline(range.start, line, &spans);
        self.note
            .code
            .extend(spans.into_iter().map(|span| range.start + span.start..range.start + span.end));
    }

    /// Whether a line is in a block of code, its first and last lines too.
    fn is_fenced(&mut self, range: &Range<usize>, line: &str) -> bool {
        let step = self.fences.line(line);
        match step {
            code::Line::Opening => {
                self.block.get_or_insert(range.start);
                true
            }
            code::Line::Inside => true,
            code::Line::Closing | code::Line::After => {
                let is_in = step == code::Line::Closing;
                let end = if is_in { range.end } else { range.start };
                self.note.code.extend(self.block.take().map(|start| start..end));
                is_in
            }
            code::Line::Text => false,
        }
    }

    /// Links and tags, past the line's own code.
    fn inline(&mut self, start: usize, line: &str, spans: &[Range<usize>]) {
        let bytes = line.as_bytes();
        let first = self.note.links.len();
        let mut spans = spans.iter().peekable();
        let mut open: Vec<usize> = Vec::new();
        let mut at = 0;
        while at < bytes.len() {
            if let Some(span) = spans.next_if(|span| span.start <= at) {
                at = at.max(span.end);
                continue;
            }
            match bytes[at] {
                b'\\' if bytes.get(at + 1).is_some_and(u8::is_ascii_punctuation) => at += 1,
                b'[' => {
                    if let Some(link) = wikilink(self.text, start + at, start + line.len()) {
                        at = link.range.end - start;
                        self.note.links.push(link);
                        continue;
                    }
                    open.push(at);
                }
                b']' => {
                    if let Some(from) = open.pop()
                        && bytes.get(at + 1) == Some(&b'(')
                        && let Some(end) = self.markdown_link(start, line, from, at)
                    {
                        at = end;
                        continue;
                    }
                }
                b'#' if at == 0 || is_before_tag(line, at) => {
                    let length =
                        line[at + 1..].find(|char| !is_in_tag(char)).unwrap_or(line.len() - at - 1);
                    let end = at + 1 + length;
                    let name = line[at + 1..end].trim_matches('/');
                    if name.contains(|char: char| !char.is_numeric()) {
                        let range = Some(start + at..start + end);
                        self.note.tags.push(Tag { name: name.to_owned(), range });
                    }
                    at = end;
                    continue;
                }
                _ => {}
            }
            at += 1;
        }
        let links = &mut self.note.links[first..];
        if !links.is_empty() {
            links.sort_by_key(|link| link.range.start);
            let context = context(line);
            for link in links {
                link.line = self.line;
                link.context = context.clone();
            }
        }
    }

    /// `[text](destination "title")`, whose `]` is at `close`. Kept when it
    /// may name a file of the vault; returns where to go on, None when it is
    /// no link.
    fn markdown_link(
        &mut self,
        start: usize,
        line: &str,
        from: usize,
        close: usize,
    ) -> Option<usize> {
        let (destination, end) = destination(line, close + 2)?;
        let written = &line[destination.clone()];
        if written.is_empty() || written.starts_with('#') || is_url(written) {
            return Some(end);
        }
        let name = written.find('#').unwrap_or(written.len());
        let anchor = written[name..].strip_prefix('#').map(decoded);
        let (heading, block) = anchored(anchor.as_deref());
        let is_embed = from > 0 && line.as_bytes()[from - 1] == b'!';
        let text = &line[from + 1..close];
        self.note.links.push(Link {
            target: decoded(&written[..name]),
            heading,
            block,
            alias: (!text.is_empty()).then(|| text.to_owned()),
            is_embed,
            is_markdown: true,
            is_property: false,
            range: start + from - usize::from(is_embed)..start + end,
            target_range: start + destination.start..start + destination.start + name,
            line: 0,
            context: Arc::default(),
        });
        Some(end)
    }
}

/// `# Text`, in the first column. Its closing `#`s are only those after a
/// space: `# C#` is C#.
fn heading(line: &str) -> Option<(usize, &str)> {
    let level = line.bytes().take_while(|byte| *byte == b'#').count();
    let text = line[level..].strip_prefix([' ', '\t'])?.trim_matches([' ', '\t']);
    let open = text.trim_end_matches('#');
    let text = if open.is_empty() || open.ends_with([' ', '\t']) { open.trim_end() } else { text };
    ((1..=6).contains(&level) && !text.is_empty()).then_some((level, text))
}

/// `- [ ] text`: where its status is, the status, the text.
fn task(line: &str) -> Option<(usize, char, &str)> {
    let blank = [' ', '\t'];
    let rest = line.trim_start_matches(blank);
    let rest = match rest.strip_prefix(['-', '*', '+']) {
        Some(rest) => rest,
        None => {
            let digits = rest.trim_start_matches(|char: char| char.is_ascii_digit());
            (digits.len() < rest.len()).then(|| digits.strip_prefix(['.', ')'])).flatten()?
        }
    };
    let inner = rest.trim_start_matches(blank).strip_prefix('[')?;
    let status = inner.chars().next()?;
    let text = inner[status.len_utf8()..].strip_prefix(']')?;
    let is_apart = rest.starts_with(blank) && text.starts_with(blank);
    is_apart.then(|| (line.len() - inner.len(), status, text.trim_start_matches(blank)))
}

/// `text ^id`, or `^id` on a line of its own, after a table or a list.
fn block(line: &str) -> Option<&str> {
    let line = line.trim_end();
    let (before, id) = line.rsplit_once('^')?;
    let is_id =
        !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-');
    let is_apart = before.is_empty() || before.ends_with(char::is_whitespace);
    (is_id && is_apart).then_some(id)
}

/// Code between backticks: as many after it as before it.
pub(crate) fn spans(line: &str) -> Vec<Range<usize>> {
    let bytes = line.as_bytes();
    let mut runs: Vec<Range<usize>> = Vec::new();
    let mut at = 0;
    while let Some(found) = line[at..].find('`') {
        let start = at + found;
        at = start + bytes[start..].iter().take_while(|byte| **byte == b'`').count();
        runs.push(start..at);
    }
    let mut spans = Vec::new();
    if runs.len() < 2 {
        return spans;
    }
    // The last run of each length: without one left there is no use looking.
    let last: HashMap<usize, usize> =
        runs.iter().enumerate().map(|(place, run)| (run.len(), place)).collect();
    let mut place = 0;
    while place < runs.len() {
        let length = runs[place].len();
        if last[&length] > place {
            let start = runs[place].start;
            place += 1;
            while runs[place].len() != length {
                place += 1;
            }
            spans.push(start..runs[place].end);
        }
        place += 1;
    }
    spans
}

/// `[[Target#Heading|alias]]` whose first `[` is at `start`, with the `!`
/// before it; all of it before `end`.
fn wikilink(text: &str, start: usize, end: usize) -> Option<Link> {
    let rest = text[start..end].strip_prefix("[[")?;
    let length = rest.find(['[', ']', '\n'])?;
    if length == 0 || !rest[length..].starts_with("]]") {
        return None;
    }
    let inner = &rest[..length];
    // In a table the bar is escaped: `[[Note\|alias]]`.
    let (named, alias) = match inner.split_once('|') {
        Some((named, alias)) => {
            (named.strip_suffix('\\').unwrap_or(named), Some(alias.replace("\\|", "|")))
        }
        None => (inner, None),
    };
    let (target, anchor) = match named.split_once('#') {
        Some((target, anchor)) => (target, Some(anchor)),
        None => (named, None),
    };
    let (heading, block) = anchored(anchor);
    let is_embed = text[..start].ends_with('!');
    let target_start = start + 2 + target.len() - target.trim_start().len();
    let target = target.trim();
    Some(Link {
        target: target.to_owned(),
        heading,
        block,
        alias,
        is_embed,
        is_markdown: false,
        is_property: false,
        range: start - usize::from(is_embed)..start + 2 + length + 2,
        target_range: target_start..target_start + target.len(),
        line: 0,
        context: Arc::default(),
    })
}

/// The heading, or the block.
fn anchored(anchor: Option<&str>) -> (Option<String>, Option<String>) {
    match anchor.map(|anchor| anchor.strip_prefix('^').ok_or(anchor)) {
        None => (None, None),
        Some(Ok(block)) => (None, Some(block.to_owned())),
        Some(Err(heading)) => (Some(heading.to_owned()), None),
    }
}

/// Parentheses in a destination, as other readers of Markdown bound them:
/// each may be the start of a link, looked at again.
const DEEPEST: i32 = 32;

/// The destination that starts at `at`, after `](`, and where the link ends:
/// CommonMark's rules, on one line.
pub(crate) fn destination(line: &str, at: usize) -> Option<(Range<usize>, usize)> {
    let blank = [' ', '\t'];
    let rest = line[at..].trim_start_matches(blank);
    let start = line.len() - rest.len();
    let (range, rest) = if let Some(inner) = rest.strip_prefix('<') {
        let length = inner.find(['<', '>']).filter(|at| inner[*at..].starts_with('>'))?;
        (start + 1..start + 1 + length, &inner[length + 1..])
    } else {
        let mut depth = 0;
        let mut was_escape = false;
        let ends = |char: char| {
            if std::mem::take(&mut was_escape) {
                return false;
            }
            match char {
                '\\' => was_escape = true,
                '(' => depth += 1,
                ')' => depth -= 1,
                _ => {}
            }
            !(0..=DEEPEST).contains(&depth) || char.is_whitespace()
        };
        let length = rest.find(ends).filter(|at| !rest[*at..].starts_with('('))?;
        (start..start + length, &rest[length..])
    };
    let after = rest.trim_start_matches(blank);
    let after = match after.chars().next()? {
        quote @ ('"' | '\'') if after.len() < rest.len() => {
            let title = &after[1..];
            title[title.find(quote)? + 1..].trim_start_matches(blank)
        }
        _ => after,
    };
    after.starts_with(')').then(|| (range, line.len() - after.len() + 1))
}

/// `https://…`, `mailto:…`: something with a scheme, which a file's name
/// can't have, `:` being refused in one.
pub(crate) fn is_url(destination: &str) -> bool {
    destination.split_once(':').is_some_and(|(scheme, _)| {
        scheme.len() > 1
            && scheme.starts_with(|char: char| char.is_ascii_alphabetic())
            && scheme.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"+.-".contains(&byte))
    }) || destination.starts_with("//")
}

/// Without its `%20`s; as it is when they don't make text.
pub(crate) fn decoded(written: &str) -> String {
    if !written.contains('%') {
        return written.to_owned();
    }
    let mut bytes = Vec::with_capacity(written.len());
    let mut rest = written.as_bytes();
    while let Some((&byte, after)) = rest.split_first() {
        rest = after;
        if byte != b'%' {
            bytes.push(byte);
            continue;
        }
        let digit = |at: usize| rest.get(at).and_then(|digit| char::from(*digit).to_digit(16));
        let (Some(high), Some(low)) = (digit(0), digit(1)) else { return written.to_owned() };
        bytes.push((high * 16 + low) as u8);
        rest = &rest[2..];
    }
    String::from_utf8(bytes).unwrap_or_else(|_| written.to_owned())
}

/// A tag starts a line, or is after a space or a bracket.
pub(crate) fn is_before_tag(line: &str, at: usize) -> bool {
    line[..at].ends_with(|char: char| char.is_whitespace() || char == '(')
}

/// Letters, digits, `_`, `-`, `/`, and any sign that isn't punctuation: an
/// emoji too, whose parts a joiner holds together.
pub(crate) fn is_in_tag(char: char) -> bool {
    match char {
        '_' | '-' | '/' | '\u{200d}' => true,
        '\u{2000}'..='\u{206f}' | '\u{2e00}'..='\u{2e7f}' | '\u{3000}'..='\u{3003}' => false,
        char if char.is_ascii() => char.is_ascii_alphanumeric(),
        char => !char.is_whitespace() && !char.is_control(),
    }
}

/// The quote that a property's text is in where `before` ends.
pub(crate) fn quote_open(before: &str) -> Option<char> {
    let mut open = None;
    let mut last = ' ';
    let mut chars = before.chars();
    while let Some(char) = chars.next() {
        match open {
            Some('"') if char == '\\' => drop(chars.next()),
            Some(quote) if char == quote => open = None,
            // `Bob's` opens nothing; the second of `''` opens it again.
            None if matches!(char, '"' | '\'') && !last.is_alphanumeric() => open = Some(char),
            _ => {}
        }
        last = char;
    }
    open
}

fn context(line: &str) -> Arc<str> {
    names::cut(line.trim(), 300).into()
}
