//! What typing in a note asks for, and what the vault offers: a link, a
//! heading of the note it names, a tag, a property, or a command.

use std::cmp::Reverse;
use std::ops::Range;

use jiff::ZonedDateTime;
use overterm_text::Rope;
use overterm_text::position::{line, line_start};

use crate::index::Index;
use crate::obsidian::Settings;
use crate::{code, names, parser, slash, vault};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wanted {
    /// `[[Pla`
    Link,
    /// `[[Plan#Go`, of the note named; an empty name is the note itself.
    Heading { of: String },
    /// `#pro`, or in the properties `tags: [pro`.
    Tag,
    /// `sta` where a line of the properties starts.
    Property,
    /// `/tab` where a line starts.
    Command,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Completion {
    pub wanted: Wanted,
    /// What is typed of it so far.
    pub typed: String,
    /// What a candidate's text is put in place of, in the note.
    pub range: Range<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub label: String,
    pub detail: String,
    pub text: String,
    /// Where the caret goes in `text`.
    pub caret: usize,
}

/// Longer than any list a person reads.
const MOST: usize = 50;

impl Completion {
    /// What the caret at `at` asks for. In code nothing does.
    pub fn at(text: &Rope, at: usize) -> Option<Self> {
        let start = line_start(text, line(text, at));
        let before = text.slice(start..at).to_string();
        let (wanted, from) = if is_in_front_matter(text, at) {
            in_properties(&before).or_else(|| in_tag_list(text, start, &before))?
        } else {
            in_text(&before).filter(|_| !code::is_in_block(text, start))?
        };
        let typed = before[from..].to_owned();
        let mut range = start + from..at;
        match wanted {
            // The slash goes too.
            Wanted::Command => range.start -= 1,
            // The end of the link, when it is there already.
            Wanted::Link | Wanted::Heading { .. } => {
                let mut next = text.slice(at..).chars();
                if next.next() == Some(']') && next.next() == Some(']') {
                    range.end += 2;
                }
            }
            Wanted::Tag | Wanted::Property => {}
        }
        Some(Self { wanted, typed, range })
    }

    /// What there is for it, the likeliest first, in the note at `source`.
    pub fn candidates(
        &self,
        index: &Index,
        source: &str,
        settings: &Settings,
        now: &ZonedDateTime,
    ) -> Vec<Candidate> {
        let candidate = |label: &str, detail: String, text: String| {
            let caret = text.len();
            Candidate { label: label.to_owned(), detail, text, caret }
        };
        let typed = names::plain(self.typed.trim());
        let has = |name: &str| names::plain(name).contains(&typed);
        // The most used first.
        let ranked = |mut all: Vec<(String, usize)>| {
            all.retain(|(name, _)| has(name));
            all.sort_by(|one, other| (Reverse(one.1), &one.0).cmp(&(Reverse(other.1), &other.0)));
            all.truncate(MOST);
            all
        };
        match &self.wanted {
            Wanted::Link => {
                let mut paths = index.find(&self.typed, 40);
                if !typed.is_empty() {
                    let files = index.files().map(|(path, _)| path);
                    let files = files.filter(|path| index.note(path).is_none() && has(path));
                    paths.extend(files.take(MOST - paths.len()));
                }
                let link = |path: &str| {
                    let text = index.resolver().link_text(path, source, settings.link_format);
                    let folder = names::folder(path).to_owned();
                    candidate(vault::title(path), folder, format!("{text}]]"))
                };
                paths.into_iter().map(link).collect()
            }
            Wanted::Heading { of } => {
                let path = if of.is_empty() {
                    Some(source)
                } else {
                    index.resolver().resolve(of, source).map(|path| &**path)
                };
                let note = path.and_then(|path| index.note(path));
                let headings = note.into_iter().flat_map(|note| &note.headings);
                let heading = |it: &parser::Heading| {
                    let text = format!("{}]]", parser::anchor(&it.text));
                    candidate(&it.text, "#".repeat(it.level), text)
                };
                headings.filter(|it| has(&it.text)).map(heading).collect()
            }
            Wanted::Tag => {
                let tags = ranked(index.tags()).into_iter();
                tags.map(|(tag, count)| candidate(&tag, count.to_string(), tag.clone())).collect()
            }
            Wanted::Property => {
                let names = index.property_names().into_iter();
                let names = ranked(names.map(|(name, count)| (name.to_owned(), count)).collect());
                let property = |(name, count): (String, usize)| {
                    candidate(&name, count.to_string(), format!("{name}: "))
                };
                names.into_iter().map(property).collect()
            }
            Wanted::Command => {
                let commands = slash::commands(&self.typed, now).into_iter();
                let command = |it: slash::Command| Candidate {
                    label: it.label.to_owned(),
                    detail: it.detail,
                    text: it.text,
                    caret: it.caret,
                };
                commands.map(command).collect()
            }
        }
    }
}

type Found = Option<(Wanted, usize)>;

/// In a note's text, of the line up to the caret: what, and where what was
/// typed of it starts.
fn in_text(line: &str) -> Found {
    if let Some(typed) = line.trim_start_matches([' ', '\t']).strip_prefix('/')
        && typed.chars().all(char::is_alphanumeric)
    {
        return Some((Wanted::Command, line.len() - typed.len()));
    }
    in_link(line).or_else(|| {
        let start = tag_start(line);
        let before = line[..start].strip_suffix('#')?;
        // `#` alone at a line's start begins a heading.
        let is_heading = before.is_empty() && start == line.len();
        ((before.is_empty() || parser::is_before_tag(line, before.len())) && !is_heading)
            .then_some((Wanted::Tag, start))
    })
}

fn in_link(line: &str) -> Found {
    let start = line.rfind("[[")? + 2;
    let inner = &line[start..];
    if inner.contains("]]") || inner.contains('|') {
        return None;
    }
    // Of `Plan#Goals#Ne` the last.
    let Some(hash) = inner.rfind('#') else { return Some((Wanted::Link, start)) };
    let of = inner[..inner.find('#').unwrap_or(hash)].to_owned();
    Some((Wanted::Heading { of }, start + hash + 1))
}

/// In the properties `#` begins a comment and `/` a path.
fn in_properties(line: &str) -> Found {
    let is_name = |char: char| char.is_alphanumeric() || matches!(char, '_' | '-');
    if line.starts_with(char::is_alphanumeric) && line.chars().all(is_name) {
        return Some((Wanted::Property, 0));
    }
    let start = tag_start(line);
    let is_tags = line.split_once(':').is_some_and(|(name, _)| {
        // After the name, `[` and the tags before it.
        let before = line[..start].get(name.len() + 1..).unwrap_or("x").trim();
        let before = before.strip_suffix('#').unwrap_or(before).trim_end();
        let before = before.strip_prefix('[').unwrap_or(before);
        is_tags(name) && !before.contains(']') && (before.is_empty() || before.ends_with(','))
    });
    if is_tags { Some((Wanted::Tag, start)) } else { in_link(line) }
}

/// `  - pro` under `tags:`, as Obsidian writes them.
fn in_tag_list(text: &Rope, start: usize, typed: &str) -> Found {
    let item = |line: &str| line.trim_start_matches([' ', '\t']).starts_with("- ");
    let from = tag_start(typed);
    let before = typed[..from].trim();
    if !item(typed) || !matches!(before, "-" | "- #" | "- \"" | "- '") {
        return None;
    }
    let mut above = (0..line(text, start)).rev().map(|number| whole(text, number));
    let name = above.find(|line| !item(line))?;
    name.strip_suffix(':').is_some_and(is_tags).then_some((Wanted::Tag, from))
}

fn is_tags(name: &str) -> bool {
    name.eq_ignore_ascii_case("tags") || name.eq_ignore_ascii_case("tag")
}

/// Where the tag's letters at the end of `line` start.
fn tag_start(line: &str) -> usize {
    line.trim_end_matches(parser::is_in_tag).len()
}

/// A line, without the blanks at its end.
fn whole(text: &Rope, number: usize) -> String {
    let range = line_start(text, number)..line_start(text, number + 1);
    let mut line = text.slice(range).to_string();
    line.truncate(line.trim_end().len());
    line
}

/// Whether the caret is in the note's properties: those still being written,
/// with no end yet, too. It reads up to the caret, no further.
fn is_in_front_matter(text: &Rope, at: usize) -> bool {
    let mut above = (0..line(text, at)).map(|number| whole(text, number));
    above.next().is_some_and(|first| first == "---")
        && above.all(|line| line != "---" && line != "...")
}
