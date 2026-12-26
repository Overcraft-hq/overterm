//! A note in parts: what is under each heading, and what an embed names.

use std::collections::HashMap;
use std::ops::Range;

use crate::names;
use crate::parser::{self, Note};

/// A heading and what is under it, to the next one as high.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    /// Its level, its words and which of the same it is: what a fold is kept
    /// by while the note is edited.
    pub key: (usize, String, usize),
    /// The heading's line, its ending too.
    pub heading: Range<usize>,
    /// What folding it hides.
    pub body: Range<usize>,
}

/// The sections of a note of `length` bytes that have something under them.
pub fn sections(note: &Note, length: usize) -> Vec<Section> {
    let mut seen: HashMap<(usize, &str), usize> = HashMap::new();
    let mut ends = vec![length; note.headings.len()];
    // From the last up: the headings that are open under each level.
    let mut next = [length; 7];
    for (heading, end) in note.headings.iter().zip(&mut ends).rev() {
        *end = next[heading.level.min(6)];
        next[heading.level.min(6)..].fill(heading.range.start);
    }
    let sections = note.headings.iter().zip(ends).filter_map(|(heading, end)| {
        let count = seen.entry((heading.level, &heading.text)).or_default();
        *count += 1;
        Some(Section {
            key: (heading.level, heading.text.clone(), *count - 1),
            heading: heading.range.clone(),
            body: heading.range.end..end,
        })
        .filter(|section| !section.body.is_empty())
    });
    sections.collect()
}

/// The section to fold at `caret`: the one whose heading it is on, else the
/// nearest it is under.
pub fn section_at(sections: &[Section], caret: usize) -> Option<&Section> {
    let is_on = |section: &&Section| section.heading.contains(&caret);
    let is_under = |section: &&Section| {
        section.body.contains(&caret) || (caret == section.body.end && caret > section.body.start)
    };
    let on = sections.iter().find(is_on);
    on.or_else(|| sections.iter().filter(is_under).min_by_key(|section| section.body.len()))
}

/// What `![[Note#anchor]]` shows of a note: all but its properties; what is
/// under a heading, with it; or the paragraph, item or table that a block's
/// id names, without the id. None when there is no such part.
pub fn part<'a>(text: &'a str, anchor: Option<&str>) -> Option<&'a str> {
    let note = parser::parse(text);
    let Some(anchor) = anchor.filter(|anchor| !anchor.is_empty()) else {
        return Some(&text[note.front_matter.map_or(0, |front| front.range.end)..]);
    };
    let line = note.line_of(anchor)?;
    if !anchor.rsplit('#').next().unwrap_or(anchor).trim_start().starts_with('^') {
        let at = note.headings.iter().position(|heading| heading.line == line)?;
        let heading = &note.headings[at];
        let next = note.headings[at + 1..].iter().find(|next| next.level <= heading.level);
        let end = next.map_or(text.len(), |next| next.range.start);
        return Some(text[heading.range.start..end].trim_end_matches(['\n', '\r']));
    }
    let from = note.headings.iter().rev().find(|heading| heading.line < line);
    let from = from.map(|heading| heading.range.end);
    let from = from.or(note.front_matter.map(|front| front.range.end)).unwrap_or(0);
    // From what is certainly not of it, a heading or the properties.
    let end = nth_line_end(text, line);
    let lines: Vec<&str> = text[from..end].split_inclusive('\n').collect();
    let (own, above) = lines.split_last()?;
    let words = own.trim_end().rsplit_once('^')?.0.trim_end();
    let is_item = {
        let words = own.trim_start();
        ["- ", "* ", "+ "].iter().any(|marker| words.starts_with(marker))
            || words.starts_with(|char: char| char.is_ascii_digit())
    };
    let is_empty = |line: &&&str| line.trim().is_empty();
    let height = if words.is_empty() {
        // Alone after an empty line it names what is before that too.
        let gap = above.iter().rev().take_while(is_empty).count();
        gap + above.iter().rev().skip(gap).take_while(|line| !is_empty(line)).count()
    } else if is_item {
        0
    } else {
        above.iter().rev().take_while(|line| !is_empty(line)).count()
    };
    let own_start = end - own.len();
    let start = own_start - above[above.len() - height..].iter().map(|it| it.len()).sum::<usize>();
    let part = text[start..own_start + words.len()].trim_end_matches(['\n', '\r']);
    Some(part).filter(|part| !part.is_empty())
}

/// A glance at a note where a link to it is: its first lines under its name,
/// or those of the part that `anchor` names.
pub fn glance(title: &str, text: &str, anchor: Option<&str>, lines: usize, most: usize) -> String {
    let heading = match anchor {
        Some(anchor) => format!("{title} › {anchor}"),
        None => title.to_owned(),
    };
    let body = part(text, anchor).unwrap_or_default().trim();
    if body.is_empty() {
        let nothing =
            if anchor.is_none() { "(an empty note)" } else { "(nothing under that heading)" };
        return format!("{heading}\n\n{nothing}");
    }
    let end =
        body.match_indices('\n').nth(lines.saturating_sub(1)).map_or(body.len(), |(at, _)| at);
    let shown = names::cut(&body[..end], most);
    let more = if shown.len() < body.len() { "\n…" } else { "" };
    format!("{heading}\n\n{shown}{more}")
}

/// Where the line of this number ends, its ending too.
fn nth_line_end(text: &str, line: usize) -> usize {
    text.match_indices('\n').nth(line).map_or(text.len(), |(at, _)| at + 1)
}
