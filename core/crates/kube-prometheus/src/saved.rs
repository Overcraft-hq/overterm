//! The queries that a person wrote for a context, for their own numbers: requests, a queue's
//! length.
//!
//! What a query says is the person's. What it may cost isn't: before it is sent each of its
//! selectors has to say `namespace="$ns"` and whose pods it means, with nothing around it. So
//! it reads the series of one workload, and never all of a namespace's or a cluster's. Nor
//! may there be a query inside a query, or a range longer than an hour, for those are read
//! again for every point.
//!
//! `$ns` and `$name` are filled in as names, `$pod` as the pattern of the workload's pods'
//! names, `$w` as the stretch over which a rate is taken here.

use std::ops::Range;

use crate::page::pods_named;
use crate::query::{duration, pattern, quoted};

/// How many of a context's are asked.
pub const MOST: usize = 6;
/// The characters of one: it goes into an address.
const LONGEST: usize = 2_000;
/// What a range may be long, in seconds.
const RANGE: f64 = 3_600.0;

/// Whose numbers they are to be.
#[derive(Clone, Copy, Debug)]
pub struct Of<'a> {
    pub namespace: &'a str,
    pub kind: &'a str,
    pub name: &'a str,
    /// Over how many seconds a rate is taken.
    pub window: i64,
}

/// `query` for a workload; or, in half a sentence, why it isn't sent.
pub fn fill(query: &str, of: &Of) -> Result<String, String> {
    let query = query.trim();
    if query.is_empty() {
        return Err("it is empty.".into());
    }
    if query.chars().count() > LONGEST {
        return Err(format!("it is longer than {LONGEST} characters."));
    }
    let tokens = tokens(query)?;
    let mut check = Check { tokens: &tokens, at: 0, of, filled: Vec::new() };
    while check.at < tokens.len() {
        check.token()?;
    }
    let mut out = String::with_capacity(query.len() + 64);
    let mut from = 0;
    for (range, text) in check.filled {
        out.push_str(&query[from..range.start]);
        out.push_str(&text);
        from = range.end;
    }
    out.push_str(&query[from..]);
    Ok(out)
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind<'a> {
    Word(&'a str),
    /// With its quotes.
    Text(&'a str),
    Number(&'a str),
    /// `$pod`, without its `$`.
    Hole(&'a str),
    Mark(&'a str),
}

struct Token<'a> {
    kind: Kind<'a>,
    range: Range<usize>,
}

fn is_in_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// PromQL's words, without its comments.
fn tokens(query: &str) -> Result<Vec<Token<'_>>, String> {
    let mut tokens = Vec::new();
    let mut at = 0;
    while let Some(first) = query[at..].chars().next() {
        let rest = &query[at..];
        let until = |is_in: &dyn Fn(char) -> bool| rest.find(|c| !is_in(c)).unwrap_or(rest.len());
        let begins_number = |rest: &str| rest.starts_with(|c: char| c.is_numeric());
        let kind = match first {
            _ if first.is_whitespace() => {
                at += first.len_utf8();
                continue;
            }
            '#' => {
                at += rest.find('\n').unwrap_or(rest.len());
                continue;
            }
            '"' | '\'' | '`' => {
                let end = end_of_text(rest, first).ok_or("a string isn't closed.")?;
                Kind::Text(&rest[..end])
            }
            '$' => {
                let end = rest[1..].find(|c| !is_in_word(c)).map_or(rest.len(), |end| end + 1);
                Kind::Hole(&rest[1..end])
            }
            _ if begins_number(rest) || first == '.' && begins_number(&rest[1..]) => {
                Kind::Number(&rest[..until(&|c| is_in_word(c) || c == '.')])
            }
            _ if is_in_word(first) => Kind::Word(&rest[..until(&|c| is_in_word(c) || c == ':')]),
            _ => {
                let two = ["=~", "!~", "!=", "==", "<=", ">="];
                let two = two.into_iter().find(|two| rest.starts_with(two));
                Kind::Mark(two.unwrap_or(&rest[..first.len_utf8()]))
            }
        };
        let length = match kind {
            Kind::Hole(name) => name.len() + 1,
            Kind::Word(text) | Kind::Text(text) | Kind::Number(text) | Kind::Mark(text) => {
                text.len()
            }
        };
        tokens.push(Token { kind, range: at..at + length });
        at += length;
    }
    Ok(tokens)
}

/// Where the text ends that `rest` begins with.
fn end_of_text(rest: &str, quote: char) -> Option<usize> {
    let mut is_escaped = false;
    for (at, c) in rest.char_indices().skip(1) {
        match c {
            _ if is_escaped => is_escaped = false,
            '\\' if quote != '`' => is_escaped = true,
            _ if c == quote => return Some(at + 1),
            _ => {}
        }
    }
    None
}

/// What a text between quotes says. `None` for an escape that Go doesn't have, or that isn't
/// a character.
fn unquoted(text: &str) -> Option<String> {
    let inside = &text[1..text.len() - 1];
    if text.starts_with('`') {
        return Some(inside.into());
    }
    let mut out = String::new();
    let mut chars = inside.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        let length = match chars.next()? {
            c @ ('\\' | '"' | '\'') => {
                out.push(c);
                continue;
            }
            'n' => {
                out.push('\n');
                continue;
            }
            't' => {
                out.push('\t');
                continue;
            }
            // Those that nobody writes into a name are read too: Prometheus does.
            c @ ('r' | 'a' | 'b' | 'f' | 'v') => {
                out.push(match c {
                    'r' => '\r',
                    'a' => '\u{7}',
                    'b' => '\u{8}',
                    'f' => '\u{c}',
                    _ => '\u{b}',
                });
                continue;
            }
            'x' => 2,
            'u' => 4,
            'U' => 8,
            _ => return None,
        };
        let digits: String = chars.by_ref().take(length).collect();
        let is_code = digits.len() == length && digits.bytes().all(|b| b.is_ascii_hexdigit());
        let code = u32::from_str_radix(&digits, 16).ok().filter(|_| is_code)?;
        out.push(char::from_u32(code)?);
    }
    Some(out)
}

const LISTS: [&str; 6] = ["by", "without", "on", "ignoring", "group_left", "group_right"];
const AGGREGATIONS: [&str; 14] = [
    "sum",
    "min",
    "max",
    "avg",
    "group",
    "stddev",
    "stdvar",
    "count",
    "count_values",
    "bottomk",
    "topk",
    "quantile",
    "limitk",
    "limit_ratio",
];

struct Check<'a, 'q> {
    tokens: &'a [Token<'q>],
    at: usize,
    of: &'a Of<'a>,
    filled: Vec<(Range<usize>, String)>,
}

impl<'q> Check<'_, 'q> {
    fn kind(&self, at: usize) -> Option<Kind<'q>> {
        self.tokens.get(at).map(|token| token.kind)
    }

    fn is_mark(&self, at: usize, mark: &str) -> bool {
        self.kind(at) == Some(Kind::Mark(mark))
    }

    /// Goes past what stands at `at`, once it is found to be harmless.
    fn token(&mut self) -> Result<(), String> {
        match self.tokens[self.at].kind {
            Kind::Word(word) => self.word(word),
            Kind::Mark("{") => self.selector(None),
            Kind::Mark("[") => self.range(),
            Kind::Hole("w") => {
                Err("$w is filled in only inside a range's brackets: rate(…[$w]).".into())
            }
            Kind::Hole(name) => Err(format!(
                "${name} is filled in only in a label matcher's value, like namespace=\"$ns\"."
            )),
            Kind::Text(text) if has_hole(text) => Err(
                "$ns, $pod and $name are filled in only in a label matcher's value, not in other \
                 strings."
                    .into(),
            ),
            _ => {
                self.at += 1;
                Ok(())
            }
        }
    }

    /// Every word of the language may be a metric's name too, so it is one of the language's
    /// only where the grammar has a place for it. Anywhere else it is a selector.
    fn word(&mut self, word: &'q str) -> Result<(), String> {
        let small = word.to_lowercase();
        let small = &*small;
        let before = self.at.checked_sub(1).and_then(|at| self.kind(at));
        let is_number = |word: &str| ["inf", "nan"].contains(&&*word.to_lowercase());
        let ends_operand = match before {
            Some(Kind::Mark(mark)) => [")", "}", "]"].contains(&mark),
            Some(Kind::Word(word)) => is_number(word),
            Some(Kind::Number(_) | Kind::Text(_)) => true,
            _ => false,
        };
        let is_before_open = self.is_mark(self.at + 1, "(");
        if LISTS.contains(&small) && is_before_open {
            return self.labels();
        }
        let is_known = is_before_open
            || is_number(small)
            || ["group_left", "group_right"].contains(&small) && before == Some(Kind::Mark(")"))
            || ["and", "or", "unless", "atan2"].contains(&small) && ends_operand
            || AGGREGATIONS.contains(&small)
                && matches!(self.kind(self.at + 1), Some(Kind::Word(next))
                    if ["by", "without"].contains(&&*next.to_lowercase()))
            || small == "bool"
                && matches!(before, Some(Kind::Mark("==" | "!=" | "<" | ">" | "<=" | ">=")));
        if is_known {
            self.at += 1;
            return Ok(());
        }
        if small == "offset" && ends_operand {
            let at = self.at + 1 + usize::from(self.is_mark(self.at + 1, "-"));
            if matches!(self.kind(at), Some(Kind::Number(it)) if seconds(it).is_some()) {
                self.at = at + 1;
                return Ok(());
            }
        }
        if self.is_mark(self.at + 1, "{") {
            self.at += 1;
            return self.selector(Some(word));
        }
        Err(format!(
            "{word} has no label matchers: every selector needs namespace=\"$ns\" and a matcher on \
             $pod or $name."
        ))
    }

    /// Goes past the names of labels that stand in brackets behind this word.
    fn labels(&mut self) -> Result<(), String> {
        self.at += 2;
        loop {
            match self.kind(self.at) {
                Some(Kind::Word(_) | Kind::Text(_) | Kind::Mark(",")) => self.at += 1,
                Some(Kind::Mark(")")) => {
                    self.at += 1;
                    return Ok(());
                }
                _ => return Err("a list of labels (…) holds something other than names.".into()),
            }
        }
    }

    fn range(&mut self) -> Result<(), String> {
        let mut length = 0.0;
        loop {
            self.at += 1;
            match self.kind(self.at) {
                None => return Err("a range […] isn't closed.".into()),
                Some(Kind::Mark("]")) => break,
                Some(Kind::Mark(":")) => {
                    return Err(
                        "it has a subquery ([…:…]): Prometheus would evaluate it at every \
                                step."
                            .into(),
                    );
                }
                Some(Kind::Hole("w")) => {
                    length += self.of.window as f64;
                    let range = self.tokens[self.at].range.clone();
                    self.filled.push((range, duration(self.of.window)));
                }
                Some(Kind::Hole(name)) => {
                    return Err(format!("${name} isn't filled in inside a range: only $w is."));
                }
                Some(Kind::Number(text)) => {
                    let not_one = || format!("{text} isn't a duration.");
                    length += seconds(text).ok_or_else(not_one)?;
                }
                Some(_) => return Err("its range […] isn't a duration.".into()),
            }
        }
        self.at += 1;
        if length <= RANGE {
            return Ok(());
        }
        Err(format!(
            "it reads a range longer than {} at every step: use $w, or a recording rule.",
            duration(RANGE as i64)
        ))
    }

    /// What stands in `{…}`: it has to say whose series they are.
    fn selector(&mut self, metric: Option<&str>) -> Result<(), String> {
        const OTHER: &str = "a selector's {…} holds something other than label matchers.";
        let read = |text: &str| {
            unquoted(text).ok_or_else(|| format!("{text} isn't a string Prometheus reads."))
        };
        let mut metric = metric.map(str::to_owned);
        let (mut is_in_namespace, mut is_of_workload) = (false, false);
        self.at += 1;
        loop {
            let label = match self.kind(self.at) {
                None => return Err("a selector's {…} isn't closed.".into()),
                Some(Kind::Mark("}")) => break,
                Some(Kind::Mark(",")) => {
                    self.at += 1;
                    continue;
                }
                Some(Kind::Word(word)) => word.to_owned(),
                Some(Kind::Text(text)) => {
                    let text = read(text)?;
                    // Alone it is the metric's name.
                    if self.is_mark(self.at + 1, ",") || self.is_mark(self.at + 1, "}") {
                        metric = Some(text);
                        self.at += 1;
                        continue;
                    }
                    text
                }
                Some(_) => return Err(OTHER.into()),
            };
            let (Some(Kind::Mark(sign @ ("=" | "!=" | "=~" | "!~"))), Some(Kind::Text(text))) =
                (self.kind(self.at + 1), self.kind(self.at + 2))
            else {
                return Err(OTHER.into());
            };
            let value = read(text)?;
            // The name alone: `pod=~"$pod|.*"` says it too, and means every pod.
            if label == "namespace" {
                is_in_namespace |= sign == "=" && value == "$ns";
            } else if label != "__name__" {
                is_of_workload |= match sign {
                    "=" => value == "$name",
                    "=~" => value == "$name" || value == "$pod",
                    _ => false,
                };
            }
            if has_hole(&value) {
                let is_pattern = sign.ends_with('~');
                if !is_pattern && holes(&value).any(|(_, name)| name == "pod") {
                    return Err("$pod is a pattern of the workload's pods' names: use it in a \
                                regex matcher, pod=~\"$pod\"."
                        .into());
                }
                let text = format!("\"{}\"", quoted(&self.of.filled(&value, is_pattern)));
                self.filled.push((self.tokens[self.at + 2].range.clone(), text));
            }
            self.at += 3;
        }
        self.at += 1;
        if is_in_namespace && is_of_workload {
            return Ok(());
        }
        Err(format!(
            "{}{{…}} needs namespace=\"$ns\" and pod=~\"$pod\" or a label =\"$name\", each the \
             placeholder alone, so it reads this workload's series alone.",
            metric.unwrap_or_default()
        ))
    }
}

impl Of<'_> {
    fn filled(&self, value: &str, is_pattern: bool) -> String {
        let name = |name: &str| if is_pattern { pattern(name) } else { name.to_owned() };
        let mut out = String::new();
        let mut from = 0;
        for (range, hole) in holes(value) {
            let text = match hole {
                "ns" => name(self.namespace),
                "name" => name(self.name),
                "pod" => pods_named(self.kind, self.name),
                _ => continue,
            };
            out.push_str(&value[from..range.start]);
            out.push_str(&text);
            from = range.end;
        }
        out.push_str(&value[from..]);
        out
    }
}

/// Every `$word` of `text`, and where it stands.
fn holes(text: &str) -> impl Iterator<Item = (Range<usize>, &str)> {
    text.match_indices('$').map(|(at, _)| {
        let rest = &text[at + 1..];
        let end = rest.find(|c| !is_in_word(c)).unwrap_or(rest.len());
        (at..at + 1 + end, &rest[..end])
    })
}

fn has_hole(text: &str) -> bool {
    holes(text).any(|(_, name)| ["ns", "pod", "name"].contains(&name))
}

/// `1h30m`, `90s`, `1.5`, in seconds.
fn seconds(text: &str) -> Option<f64> {
    if let Ok(seconds) = text.parse() {
        return Some(seconds);
    }
    const UNITS: [(&str, f64); 7] = [
        ("ms", 0.001),
        ("s", 1.0),
        ("m", 60.0),
        ("h", 3_600.0),
        ("d", 86_400.0),
        ("w", 604_800.0),
        ("y", 31_536_000.0),
    ];
    let mut all = 0.0;
    let mut rest = text;
    while !rest.is_empty() {
        let end = rest.find(|c: char| !c.is_ascii_digit())?;
        let count: f64 = rest[..end].parse().ok()?;
        rest = &rest[end..];
        let (unit, length) = UNITS.into_iter().find(|(unit, _)| rest.starts_with(unit))?;
        all += count * length;
        rest = &rest[unit.len()..];
    }
    Some(all)
}

/// Every sign of `query` that stands in no text.
#[cfg(test)]
pub(crate) fn marks(query: &str) -> Vec<String> {
    let mark = |token: &Token| match token.kind {
        Kind::Mark(mark) => Some(mark.to_owned()),
        _ => None,
    };
    tokens(query).unwrap().iter().filter_map(mark).collect()
}

#[cfg(test)]
mod tests;
