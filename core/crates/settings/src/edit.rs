//! A settings file changed in place: a value replaced on its own line, a new
//! one put before the closing brace, so that what a person wrote by hand,
//! comments and order included, stays. Line for line what the Swift app does
//! (`SettingsJSON.setting`): the two apps write the same file.

use serde_json::{Map, Value};

use crate::{read, trim_spaces};

/// `text` with `key` set to `json`, or without it where that is `None`, sure to have happened:
/// in place where the text allows, by [`setting`]'s lines first, then the member itself,
/// wherever it stands on its line and however often. Each is read again before it counts.
///
/// Every other key stays, one Overterm doesn't know and a value it can't use too. The comments
/// go only where no edit in place gets it right and the file is written whole. `None` where
/// the text doesn't parse.
pub fn edited(
    text: &str,
    key: &str,
    json: Option<&str>,
    members: Option<&[(String, String)]>,
) -> Option<String> {
    let mut wanted = read::object(text).ok()?;
    match json {
        Some(json) => _ = wanted.insert(key.to_owned(), read::value(json).ok()??),
        None => _ = wanted.remove(key),
    }
    let is_done = |edited: &String| {
        // Written twice, another reader may go by the other one.
        let times =
            |(_, all): (usize, Vec<read::Member>)| all.iter().filter(|it| it.name == key).count();
        read::object(edited).is_ok_and(|it| it == wanted)
            && read::members(edited).is_none_or(|it| times(it) <= 1)
    };
    setting(text, key, json, members)
        .filter(is_done)
        .or_else(|| member(text, key, json).filter(is_done))
        // Nothing but comments yet: they stay above.
        .or_else(|| member(&format!("{text}\n{{\n}}\n"), key, json).filter(is_done))
        .or_else(|| Some(whole(&wanted)).filter(is_done))
}

/// What a file holds, and not only what Overterm understands of it, a line each.
fn whole(object: &Map<String, Value>) -> String {
    let mut lines: Vec<String> =
        object.iter().map(|(key, it)| format!("  {}: {it}", Value::from(key.as_str()))).collect();
    lines.sort_unstable();
    if lines.is_empty() { "{\n}\n".to_owned() } else { format!("{{\n{}\n}}\n", lines.join(",\n")) }
}

/// The member itself changed, taken out or added: all around it stays, on its own line too.
/// Of a key that is written several times one is left.
fn member(text: &str, key: &str, json: Option<&str>) -> Option<String> {
    let mut text = text.to_owned();
    loop {
        let (open, all) = read::members(&text)?;
        let same: Vec<usize> = (0..all.len()).filter(|at| all[*at].name == key).collect();
        let Some(json) = json else {
            let Some(first) = same.first() else { return Some(text) };
            take_out(*first, &all, &mut text);
            continue;
        };
        if same.len() > 1 {
            take_out(same[0], &all, &mut text);
            continue;
        }
        let written = format!("{}: {json}", Value::from(key));
        if let Some(only) = same.first() {
            text.replace_range(all[*only].value.clone(), json);
        } else if let Some(last) = all.last() {
            text.insert_str(last.value.end, &format!(", {written}"));
        } else {
            text.insert_str(open + 1, &format!(" {written} "));
        }
        return Some(text);
    }
}

/// Takes a member out with one comma: the one after it, else the one before. A comment beside
/// it stays; a line that is left with nothing goes.
fn take_out(index: usize, all: &[read::Member], text: &mut String) {
    let it = &all[index];
    let before = || index.checked_sub(1).and_then(|at| all[at].comma);
    let mut at = it.start;
    // The later one first: the places before it hold.
    match (it.comma, before()) {
        (Some(after), _) => {
            text.remove(after);
            text.replace_range(it.start..it.value.end, "");
        }
        (None, Some(comma)) => {
            text.replace_range(it.start..it.value.end, "");
            text.remove(comma);
            at -= 1;
        }
        (None, None) => text.replace_range(it.start..it.value.end, ""),
    }
    let start = text[..at].rfind('\n').map_or(0, |it| it + 1);
    let end = text[at..].find('\n').map_or(text.len(), |it| at + it + 1);
    if start > 0 && end < text.len() && text[start..end].trim().is_empty() {
        text.replace_range(start..end, "");
    } else if text[at..].starts_with(' ') && text[..at].ends_with(' ') {
        text.remove(at);
    }
}

/// `text` with `key` set to `json` (a JSON value as text), or removed when
/// `json` is `None`.
///
/// A key on a line of its own, as the app writes them and as people do, is
/// changed on that line; a new key goes before the closing brace. An object
/// or a list a person wrote over several lines is written over several
/// again, one of `members` (the new value's entries or items, each its name
/// and its JSON) a line, each with the comments it had: above it, after it on
/// its line, inside it (moved above). An entry gone takes its comments with
/// it, and those before the closing bracket stay there. Without `members`
/// such a value becomes `json`'s one line.
///
/// `None` when the text isn't laid out so (a one-line object, say). It goes by lines
/// alone, so it may be wrong where one holds several keys: [`edited`] looks at what came
/// of it.
pub fn setting(
    text: &str,
    key: &str,
    json: Option<&str>,
    members: Option<&[(String, String)]>,
) -> Option<String> {
    let mut lines: Vec<String> = text.split('\n').map(str::to_owned).collect();
    let quoted = format!("\"{}\"", key.replace('"', "\\\""));
    if let Some(index) = lines.iter().position(|line| trim_spaces(line).starts_with(&quoted)) {
        let line = lines[index].clone();
        let after_key = line.find(&quoted)? + quoted.len();
        let colon = after_key + line[after_key..].find(':')? + 1;
        let indent = leading_space(&line);
        let rest = &line[colon..];
        let mut last = index;
        let tail;
        if let Some(end) = end_of_value(rest) {
            tail = rest[end..].to_owned();
        } else if let Some((end_line, end)) = end_of_value_over_lines(&lines, index, colon) {
            last = end_line;
            tail = lines[end_line][end..].to_owned();
            if let (Some(_), Some(members)) = (json, members) {
                let head = format!("{indent}{quoted}: ");
                if let Some(written) =
                    over_lines(&lines, index, colon, (end_line, end), &head, members, &tail)
                {
                    lines.splice(index..=last, written);
                    return Some(lines.join("\n"));
                }
            }
        } else {
            return None;
        }
        match json {
            Some(json) => {
                lines.splice(index..=last, [format!("{indent}{quoted}: {json}{tail}")]);
            }
            None => {
                lines.drain(index..=last);
            }
        }
        return Some(lines.join("\n"));
    }
    let Some(json) = json else { return Some(text.to_owned()) };
    // A new entry, before the last closing brace.
    let closing = lines.iter().rposition(|line| trim_spaces(line).starts_with('}'))?;
    // The entry before it gets a comma, if it has none.
    let previous = lines[..closing].iter().rposition(|line| !is_blank_or_comment(line))?;
    let trimmed = trim_spaces(&lines[previous]).to_owned();
    if trimmed != "{" && !trimmed.ends_with('{') {
        let comma = comma_position(&lines[previous]);
        if !trim_spaces(&lines[previous][..comma]).ends_with(',') {
            lines[previous].insert(comma, ',');
        }
    }
    let indent = lines[..closing]
        .iter()
        .rev()
        .find(|line| !is_blank_or_comment(line) && trim_spaces(line) != "{")
        .map_or_else(|| "  ".to_owned(), |line| leading_space(line));
    lines.insert(closing, format!("{indent}{quoted}: {json}"));
    Some(lines.join("\n"))
}

/// A line's leading spaces and tabs.
fn leading_space(line: &str) -> String {
    line.chars().take_while(|c| *c == ' ' || *c == '\t').collect()
}

fn is_blank_or_comment(line: &str) -> bool {
    let trimmed = trim_spaces(line);
    trimmed.is_empty()
        || trimmed.starts_with("//")
        || trimmed.starts_with("/*")
        || trimmed.starts_with('*')
}

/// A text's characters with where each starts, and its length after them.
struct Chars {
    places: Vec<(usize, char)>,
    len: usize,
}

impl Chars {
    fn new(text: &str) -> Self {
        Self { places: text.char_indices().collect(), len: text.len() }
    }

    fn count(&self) -> usize {
        self.places.len()
    }

    fn at(&self, i: usize) -> char {
        self.places[i].1
    }

    fn get(&self, i: usize) -> Option<char> {
        self.places.get(i).map(|place| place.1)
    }

    /// The byte offset of the `i`th character, the text's length past the end.
    fn offset(&self, i: usize) -> usize {
        self.places.get(i).map_or(self.len, |place| place.0)
    }

    /// The character index at byte offset `offset`.
    fn index_of(&self, offset: usize) -> usize {
        self.places.partition_point(|place| place.0 < offset)
    }
}

/// Where a scalar value starting after the colon ends (a byte offset in
/// `rest`): a string's closing quote, a one-line list's or object's closing
/// bracket, or the first comma, comment or space after a literal.
fn end_of_value(rest: &str) -> Option<usize> {
    let chars = Chars::new(rest);
    let end = chars.count();
    let mut index = 0;
    while index < end && matches!(chars.at(index), ' ' | '\t') {
        index += 1;
    }
    if index >= end {
        return None;
    }
    if chars.at(index) == '"' {
        let mut i = index + 1;
        while i < end {
            if chars.at(i) == '\\' {
                i = (i + 2).min(end);
                continue;
            }
            if chars.at(i) == '"' {
                return Some(chars.offset(i + 1));
            }
            i += 1;
        }
        return None;
    }
    if matches!(chars.at(index), '[' | '{') {
        let mut i = index + 1;
        let mut depth = 1;
        let mut in_string = false;
        while i < end {
            if in_string && chars.at(i) == '\\' {
                i = (i + 2).min(end);
                continue;
            }
            if chars.at(i) == '"' {
                in_string = !in_string;
            }
            if !in_string {
                if matches!(chars.at(i), '[' | '{') {
                    depth += 1;
                }
                if matches!(chars.at(i), ']' | '}') {
                    depth -= 1;
                    if depth == 0 {
                        return Some(chars.offset(i + 1));
                    }
                }
            }
            i += 1;
        }
        return None;
    }
    let mut i = index;
    while i < end && !matches!(chars.at(i), ',' | '/' | ' ' | '\t') {
        i += 1;
    }
    Some(chars.offset(i))
}

/// Where an object or a list that opens after the colon (byte `colon`) on
/// `lines[start]` closes, over the lines after it: its line, and the byte
/// just past its closing bracket. Strings and comments are passed over.
/// `None` when the value isn't one, or never closes.
fn end_of_value_over_lines(lines: &[String], start: usize, colon: usize) -> Option<(usize, usize)> {
    let mut depth = 0;
    let mut in_string = false;
    let mut in_block_comment = false;
    for (line_index, line) in lines.iter().enumerate().skip(start) {
        let chars = Chars::new(line);
        let end = chars.count();
        let mut i = if line_index == start { chars.index_of(colon) } else { 0 };
        if line_index == start {
            // The value must open on the key's line.
            while i < end && matches!(chars.at(i), ' ' | '\t') {
                i += 1;
            }
            if i >= end || !matches!(chars.at(i), '{' | '[') {
                return None;
            }
        }
        while i < end {
            let c = chars.at(i);
            let next = chars.get(i + 1);
            if in_block_comment {
                if c == '*' && next == Some('/') {
                    in_block_comment = false;
                    i += 2;
                    continue;
                }
            } else if in_string {
                if c == '\\' {
                    i = (i + 2).min(end);
                    continue;
                }
                if c == '"' {
                    in_string = false;
                }
            } else if c == '"' {
                in_string = true;
            } else if c == '/' && next == Some('/') {
                break;
            } else if c == '/' && next == Some('*') {
                in_block_comment = true;
                i += 2;
                continue;
            } else if matches!(c, '{' | '[') {
                depth += 1;
            } else if matches!(c, '}' | ']') {
                depth -= 1;
                if depth == 0 {
                    return Some((line_index, chars.offset(i + 1)));
                }
            }
            i += 1;
        }
    }
    None
}

/// One entry of the value as written, and the comments it had.
struct Old {
    name: String,
    comments: Vec<String>,
    trailing: Vec<String>,
}

/// The comments read so far, and where each goes.
struct Comments {
    olds: Vec<Old>,
    header: Vec<String>,
    pending: Vec<String>,
}

impl Comments {
    fn route(
        &mut self,
        comment: String,
        line: usize,
        start: usize,
        depth: i32,
        last_content_line: Option<usize>,
    ) {
        if depth > 0
            && let Some(old) = self.olds.last_mut()
        {
            old.comments.push(comment); // inside an entry: kept above it
        } else if self.olds.is_empty() && line == start {
            self.header.push(comment);
        } else if let (Some(old), true) = (self.olds.last_mut(), last_content_line == Some(line)) {
            old.trailing.push(comment);
        } else {
            self.pending.push(comment);
        }
    }
}

/// A value written over several lines (`lines[start]` after byte `colon`, to
/// `end`: its line and the byte just past its closing bracket), written again
/// as `head` and its opening bracket, then `members` one a line, each with the
/// comments the entry of its name had, the comments before the closing
/// bracket, and the bracket with `tail`. `None` when its entries can't be
/// told apart (the caller then writes it on one line).
fn over_lines(
    lines: &[String],
    start: usize,
    colon: usize,
    end: (usize, usize),
    head: &str,
    members: &[(String, String)],
    tail: &str,
) -> Option<Vec<String>> {
    let mut comments = Comments { olds: Vec::new(), header: Vec::new(), pending: Vec::new() };
    let mut member_indent: Option<String> = None;
    let mut opener: Option<char> = None;
    let mut depth: i32 = 0;
    let mut in_string = false;
    let mut capturing: Option<(usize, usize)> = None;
    let mut expecting = true;
    let mut last_content_line: Option<usize> = None;
    let mut block: Option<(String, usize)> = None;

    for (line_index, line) in lines.iter().enumerate().take(end.0 + 1).skip(start) {
        let chars = Chars::new(line);
        let count = chars.count();
        let mut i = if line_index == start { chars.index_of(colon) } else { 0 };
        if line_index == start {
            while i < count && matches!(chars.at(i), ' ' | '\t') {
                i += 1;
            }
            if i >= count || !matches!(chars.at(i), '{' | '[') {
                return None;
            }
            opener = Some(chars.at(i));
            i += 1;
        }
        // The closing bracket itself isn't read.
        let limit =
            if line_index == end.0 { chars.index_of(end.1).saturating_sub(1) } else { count };
        if let Some((text, _)) = block.as_mut() {
            text.push('\n');
        }
        while i < limit {
            let c = chars.at(i);
            let next = chars.get(i + 1);
            if let Some((text, _)) = block.as_mut() {
                if c == '*' && next == Some('/') {
                    text.push_str("*/");
                    let (text, from) = block.take()?;
                    comments.route(text, from, start, depth, last_content_line);
                    i += 2;
                    continue;
                }
                text.push(c);
            } else if in_string {
                if c == '\\' {
                    i = (i + 2).min(count);
                    continue;
                }
                if c == '"' {
                    in_string = false;
                    last_content_line = Some(line_index);
                    if let Some((from_line, from)) = capturing.take() {
                        // A name over two lines is no name: Swift sliced it with another
                        // line's index. The caller writes the value on one line instead.
                        if from_line != line_index {
                            return None;
                        }
                        let raw = format!("\"{}\"", &line[chars.offset(from)..chars.offset(i)]);
                        let name = serde_json::from_str::<String>(&raw).ok()?;
                        let above = std::mem::take(&mut comments.pending);
                        comments.olds.push(Old { name, comments: above, trailing: Vec::new() });
                        expecting = false;
                    }
                }
            } else if c == '/' && next == Some('/') {
                let comment = line[chars.offset(i)..].trim_end().to_owned();
                comments.route(comment, line_index, start, depth, last_content_line);
                break;
            } else if c == '/' && next == Some('*') {
                block = Some(("/*".to_owned(), line_index));
                i += 2;
                continue;
            } else if c == '"' {
                in_string = true;
                if depth == 0 && expecting {
                    capturing = Some((line_index, i + 1));
                    let before = &line[..chars.offset(i)];
                    if member_indent.is_none() && before.chars().all(|c| c == ' ' || c == '\t') {
                        member_indent = Some(before.to_owned());
                    }
                }
            } else if matches!(c, '{' | '[') {
                depth += 1;
                last_content_line = Some(line_index);
            } else if matches!(c, '}' | ']') {
                depth -= 1;
                last_content_line = Some(line_index);
            } else if c == ',' && depth == 0 {
                expecting = true;
                last_content_line = Some(line_index);
            } else if !c.is_whitespace() {
                last_content_line = Some(line_index);
            }
            i += 1;
        }
    }
    let opener = opener?;
    if block.is_some() || in_string {
        return None;
    }
    let closer = if opener == '{' { '}' } else { ']' };
    let indent: String = head.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
    let inner = member_indent.unwrap_or_else(|| format!("{indent}  "));
    let Comments { olds, header, pending: closing } = comments;
    if members.is_empty() && header.is_empty() && closing.is_empty() {
        return Some(vec![format!("{head}{opener}{closer}{tail}")]);
    }
    let mut out = vec![match header.is_empty() {
        true => format!("{head}{opener}"),
        false => format!("{head}{opener} {}", header.join(" ")),
    }];
    for (n, (name, json)) in members.iter().enumerate() {
        let old = olds.iter().find(|old| &old.name == name);
        for comment in old.map(|old| old.comments.as_slice()).unwrap_or_default() {
            out.push(format!("{inner}{comment}"));
        }
        let comma = if n + 1 < members.len() { "," } else { "" };
        let mut line = format!("{inner}{json}{comma}");
        if let Some(old) = old
            && !old.trailing.is_empty()
        {
            line.push(' ');
            line.push_str(&old.trailing.join(" "));
        }
        out.push(line);
    }
    for comment in closing {
        out.push(format!("{inner}{comment}"));
    }
    out.push(format!("{indent}{closer}{tail}"));
    Some(out)
}

/// Where a comma goes on a value's line (a byte offset): after the value,
/// before any trailing comment.
fn comma_position(line: &str) -> usize {
    let chars = Chars::new(line);
    let count = chars.count();
    let mut in_string = false;
    let mut i = 0;
    while i < count {
        let c = chars.at(i);
        if c == '\\' && in_string {
            i = (i + 2).min(count);
            continue;
        }
        if c == '"' {
            in_string = !in_string;
        }
        if !in_string && c == '/' && chars.get(i + 1) == Some('/') {
            let mut end = i;
            while end > 0 && chars.at(end - 1) == ' ' {
                end -= 1;
            }
            return chars.offset(end);
        }
        i += 1;
    }
    line.trim_end().len()
}

#[cfg(test)]
mod tests;
