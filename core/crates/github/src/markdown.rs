//! A pull request's body (or a comment) cut into the blocks GitHub draws
//! (Swift's `MarkdownBlock`): headings, paragraphs, list items, fenced code,
//! quotes, rules and tables as their lines. Drawn natively, never as a web
//! page: an image becomes a link to it, HTML comments go. The inline syntax
//! inside a block is left to whoever draws it.

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    Heading {
        level: usize,
        text: String,
    },
    Paragraph(String),
    /// `ordinal` none for a bullet; `checked` for a task list's box.
    ListItem {
        depth: usize,
        ordinal: Option<i64>,
        checked: Option<bool>,
        text: String,
    },
    Code {
        language: Option<String>,
        text: String,
    },
    Quote(String),
    Rule,
    /// A table's rows as written.
    Table(Vec<String>),
}

/// `CharacterSet.whitespaces`.
fn is_blank(c: char) -> bool {
    c.is_whitespace() && !matches!(c, '\n'..='\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

fn trim(text: &str) -> &str {
    text.trim_matches(is_blank)
}

pub fn parse(text: &str) -> Vec<Block> {
    let stripped = strip_comments(text).replace("\r\n", "\n");
    let lines: Vec<&str> = stripped.split('\n').collect();
    let mut blocks = Vec::new();
    let (mut paragraph, mut quote, mut table): (Vec<String>, Vec<String>, Vec<String>) =
        (Vec::new(), Vec::new(), Vec::new());
    let flush = |blocks: &mut Vec<Block>,
                 paragraph: &mut Vec<String>,
                 quote: &mut Vec<String>,
                 table: &mut Vec<String>| {
        if !paragraph.is_empty() {
            blocks.push(Block::Paragraph(images(&paragraph.join("\n"))));
        }
        if !quote.is_empty() {
            blocks.push(Block::Quote(images(&quote.join("\n"))));
        }
        if !table.is_empty() {
            blocks.push(Block::Table(std::mem::take(table)));
        }
        paragraph.clear();
        quote.clear();
    };
    let mut index = 0;
    while index < lines.len() {
        let line = lines[index];
        let trimmed = trim(line);
        if let Some((marker, language)) = fence(trimmed) {
            flush(&mut blocks, &mut paragraph, &mut quote, &mut table);
            let mut body = Vec::new();
            index += 1;
            while index < lines.len() && !trim(lines[index]).starts_with(marker) {
                body.push(lines[index]);
                index += 1;
            }
            blocks.push(Block::Code { language, text: body.join("\n") });
            index += 1;
            continue;
        }
        if trimmed.is_empty() {
            flush(&mut blocks, &mut paragraph, &mut quote, &mut table);
        } else if let Some(heading) = heading(trimmed) {
            flush(&mut blocks, &mut paragraph, &mut quote, &mut table);
            blocks.push(heading);
        } else if is_rule(trimmed) {
            flush(&mut blocks, &mut paragraph, &mut quote, &mut table);
            blocks.push(Block::Rule);
        } else if let Some(rest) = trimmed.strip_prefix('>') {
            if !paragraph.is_empty() || !table.is_empty() {
                flush(&mut blocks, &mut paragraph, &mut quote, &mut table);
            }
            quote.push(trim(rest).to_owned());
        } else if trimmed.starts_with('|') {
            if !paragraph.is_empty() || !quote.is_empty() {
                flush(&mut blocks, &mut paragraph, &mut quote, &mut table);
            }
            // The header's separator row says nothing worth drawing.
            if !trimmed.chars().all(|c| "|-: ".contains(c)) {
                table.push(trimmed.to_owned());
            }
        } else if let Some(item) = list_item(line) {
            flush(&mut blocks, &mut paragraph, &mut quote, &mut table);
            blocks.push(item);
        } else {
            if !quote.is_empty() || !table.is_empty() {
                flush(&mut blocks, &mut paragraph, &mut quote, &mut table);
            }
            paragraph.push(trimmed.to_owned());
        }
        index += 1;
    }
    flush(&mut blocks, &mut paragraph, &mut quote, &mut table);
    blocks
}

fn strip_comments(text: &str) -> String {
    let mut out = text.to_owned();
    while let Some(start) = out.find("<!--") {
        match out[start + 4..].find("-->") {
            Some(end) => out.replace_range(start..start + 4 + end + 3, ""),
            None => {
                out.truncate(start);
                break;
            }
        }
    }
    out
}

/// `![alt](url)` as a link, never an image to fetch.
pub fn images(text: &str) -> String {
    if !text.contains("![") {
        return text.to_owned();
    }
    let mut out = String::new();
    let mut rest = text;
    while let Some(bang) = rest.find("![") {
        out.push_str(&rest[..bang]);
        let after = &rest[bang + 2..];
        let Some(close) = after.find("](") else {
            out.push_str("![");
            rest = after;
            continue;
        };
        let Some(end) = after[close + 2..].find(')') else {
            out.push_str("![");
            rest = after;
            continue;
        };
        let alt = &after[..close];
        let url = &after[close + 2..close + 2 + end];
        out.push_str(&format!("[🖼 {}]({url})", if alt.is_empty() { "image" } else { alt }));
        rest = &after[close + 2 + end + 1..];
    }
    out + rest
}

fn fence(trimmed: &str) -> Option<(&'static str, Option<String>)> {
    ["```", "~~~"].into_iter().find(|marker| trimmed.starts_with(marker)).map(|marker| {
        let language = trim(&trimmed[3..]);
        (marker, (!language.is_empty()).then(|| language.to_owned()))
    })
}

fn heading(trimmed: &str) -> Option<Block> {
    let hashes = trimmed.chars().take_while(|it| *it == '#').count();
    if !(1..=6).contains(&hashes) {
        return None;
    }
    let rest = &trimmed[hashes..];
    if !rest.is_empty() && !rest.starts_with(' ') {
        return None;
    }
    Some(Block::Heading { level: hashes, text: images(rest.trim_matches([' ', '#'])) })
}

fn is_rule(trimmed: &str) -> bool {
    let compact: Vec<char> = trimmed.chars().filter(|it| *it != ' ').collect();
    match compact.first() {
        Some(first) if compact.len() >= 3 && "-*_".contains(*first) => {
            compact.iter().all(|it| it == first)
        }
        _ => false,
    }
}

fn list_item(line: &str) -> Option<Block> {
    let indent: usize = line
        .chars()
        .take_while(|it| *it == ' ' || *it == '\t')
        .map(|it| if it == '\t' { 4 } else { 1 })
        .sum();
    let trimmed = trim(line);
    let mut characters = trimmed.chars();
    let (ordinal, mut body) = match (characters.next(), characters.next()) {
        (Some(marker @ ('-' | '*' | '+')), Some(' ')) => (None, &trimmed[marker.len_utf8() + 1..]),
        _ => {
            let digits: String = trimmed.chars().take_while(|it| it.is_numeric()).collect();
            let count = digits.chars().count();
            if digits.is_empty() || count > 9 {
                return None;
            }
            let after = &trimmed[digits.len()..];
            let mut rest = after.chars();
            match (rest.next(), rest.next()) {
                (Some('.' | ')'), Some(' ')) => (digits.parse().ok(), &after[2..]),
                _ => return None,
            }
        }
    };
    let mut checked = None;
    if let Some(rest) = body.strip_prefix("[ ] ") {
        checked = Some(false);
        body = rest;
    } else if body.get(..4).is_some_and(|it| it.eq_ignore_ascii_case("[x] ")) {
        checked = Some(true);
        body = &body[4..];
    }
    Some(Block::ListItem { depth: indent / 2, ordinal, checked, text: images(body) })
}
