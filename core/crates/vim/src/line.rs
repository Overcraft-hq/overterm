//! `:`, `/` and `?`: what is typed after them, and what it does.

use overterm_text::{LineEnding, position};

use crate::command::{Act, Command, Motion, Target};
use crate::key::Key;
use crate::scan::Text;
use crate::search::{Search, finder};
use crate::{Do, Pane, Vim, Work};

/// A line being typed.
#[derive(Debug, Clone)]
pub(crate) struct Line {
    /// With the `:`, `/` or `?` it begins with.
    pub text: String,
    /// What waits for the search: `d` of `d/foo`, or a motion with a count.
    pub then: Command,
}

/// What `:` and a word ask of the app.
fn app(command: &str) -> Option<Do> {
    Some(match command {
        "w" | "write" | "up" | "update" => Do::Save,
        "wa" | "wall" => Do::SaveAll,
        "q" | "quit" | "close" => Do::Close { discard: false },
        "q!" | "quit!" | "close!" => Do::Close { discard: true },
        "wq" | "x" | "xit" | "exit" => Do::SaveAndClose,
        "qa" | "qall" | "quitall" => Do::CloseAll { discard: false },
        "qa!" | "qall!" | "quitall!" => Do::CloseAll { discard: true },
        "noh" | "nohlsearch" => Do::Highlight(None),
        _ => return None,
    })
}

impl Vim {
    pub(crate) fn open_line(&mut self, first: char, command: &Command, text: &Text) {
        let mut line = first.to_string();
        if first == ':' {
            if self.leave_visual(text).is_some() {
                line.push_str("'<,'>");
            } else if let Some(count) = command.count {
                line.push('.');
                if count > 1 {
                    line.push_str(&format!(",.+{}", count - 1));
                }
            }
        }
        let then = match &command.act {
            Act::Operate(operator, _) => {
                let found = Target::Motion(Motion::Found { back: false });
                Command { act: Act::Operate(*operator, found), ..command.clone() }
            }
            _ => Command { act: Act::Move(Motion::Found { back: false }), ..command.clone() },
        };
        self.line = Some(Line { text: line, then });
    }

    pub(crate) fn key_in_line(&mut self, key: &Key, pane: &Pane) -> bool {
        let Some(line) = &mut self.line else { return false };
        match key {
            key if key.is_escape() => self.line = None,
            Key::Enter => {
                if let Some(line) = self.line.take() {
                    self.run_line(line, pane);
                }
            }
            Key::Backspace | Key::Control('h') => {
                let end = Key::typed(&line.text).last().map_or(0, |key| {
                    line.text.len() - key.as_text().map_or(1, str::len).min(line.text.len())
                });
                line.text.truncate(end);
                if line.text.is_empty() {
                    self.line = None;
                }
            }
            Key::Control('u') => line.text.truncate(1),
            Key::Control('w') => {
                let trimmed = line.text.trim_end().len();
                let word = line.text[..trimmed].rfind(' ').map_or(1, |at| at + 1);
                line.text.truncate(word.max(1));
            }
            Key::Letter(letter) => line.text.push_str(letter),
            Key::Tab => line.text.push('\t'),
            _ => return false,
        }
        true
    }

    /// Text pasted into the line, which is one line.
    pub fn paste(&mut self, text: &str) {
        if let Some(line) = &mut self.line {
            line.text.push_str(&text.replace("\r\n", " ").replace(['\r', '\n'], " "));
        }
    }

    fn run_line(&mut self, line: Line, pane: &Pane) {
        let mut chars = line.text.chars();
        let first = chars.next();
        let body = chars.as_str();
        if first == Some(':') {
            self.ex(body, pane);
            return;
        }
        let forward = first == Some('/');
        let search = if body.is_empty() {
            let last = self.memory.kept().search.clone();
            last.map(|last| Search { forward, ..last })
        } else {
            Some(Search::typed(body, forward))
        };
        let Some(search) = search else {
            self.say("No previous search");
            return;
        };
        self.look_for(search);
        self.run(&line.then, pane);
    }

    fn ex(&mut self, body: &str, pane: &Pane) {
        let mut work = self.work(pane);
        let rope = work.rope.clone();
        let text = Text::new(&rope);
        let here = text.number(work.at);
        let mut rest = body.trim();
        let mut lines = None;
        if let Some(after) = rest.strip_prefix('%') {
            rest = after;
            lines = Some((0, text.lines() - 1));
        } else if let Some(first) = self.address(&mut rest, here, &text) {
            let mut last = first;
            if let Some(after) = rest.strip_prefix(',') {
                rest = after;
                let Some(second) = self.address(&mut rest, here, &text) else {
                    self.say("Invalid range");
                    return;
                };
                last = second;
            }
            lines = Some((first.min(last), first.max(last)));
        }
        let command = rest.trim();
        if command.is_empty() {
            if let Some((_, last)) = lines {
                self.jump_from(work.at, &text);
                work.at = text.first_non_blank(text.numbered(last));
                self.goal = None;
                self.finish(work);
            }
            return;
        }
        let delimiter = |char: &char| !char.is_alphanumeric() && !matches!(char, ' ' | '"' | '|');
        if let Some(after) = command.strip_prefix('s')
            && after.chars().next().filter(delimiter).is_some()
        {
            if !self.may_change(pane) {
                return;
            }
            let (first, last) = lines.unwrap_or((here, here));
            let from = work.at;
            if self.substitute(after, first, last, &mut work) {
                self.jump_from(from, &text);
                self.finish(work);
            }
            return;
        }
        match app(command) {
            Some(ask) => self.todo.push(ask),
            None => self.say(format!("Not an editor command: {command}")),
        }
    }

    /// A line by number, `.`, `$` or a mark, with `+3` or `-` after it.
    fn address(&self, rest: &mut &str, here: usize, text: &Text) -> Option<usize> {
        let number = |rest: &mut &str| {
            let end = rest.find(|char: char| !char.is_ascii_digit()).unwrap_or(rest.len());
            let (digits, after) = rest.split_at(end);
            *rest = after;
            (end > 0).then(|| digits.parse::<usize>().unwrap_or(usize::MAX))
        };
        let last = text.lines() - 1;
        let mut line = match rest.chars().next()? {
            '.' | '$' => {
                let is_here = rest.starts_with('.');
                *rest = &rest[1..];
                if is_here { here } else { last }
            }
            '\'' => {
                let name = rest[1..].chars().next()?;
                let at = position::from_point(text.rope, self.mark(name)?);
                *rest = &rest[1 + name.len_utf8()..];
                text.number(at)
            }
            '+' | '-' => here,
            _ => number(rest)?.saturating_sub(1),
        };
        while let Some(sign @ ('+' | '-')) = rest.chars().next() {
            *rest = &rest[1..];
            let by = number(rest).unwrap_or(1);
            line = if sign == '+' { line.saturating_add(by) } else { line.saturating_sub(by) };
        }
        Some(line.min(last))
    }

    /// `:s`, after its `s`.
    fn substitute(&mut self, body: &str, first: usize, last: usize, work: &mut Work) -> bool {
        let [pattern, with, flags] = parts(body);
        let mut search = if pattern.is_empty() {
            let last = self.memory.kept().search.clone();
            let Some(last) = last else {
                self.say("No previous regular expression");
                return false;
            };
            Search { forward: true, ..last }
        } else {
            Search::typed(&pattern, true)
        };
        if flags.contains('i') || flags.contains('I') {
            search.query.match_case = !flags.contains('i');
        }
        self.look_for(search.clone());
        let Some(finder) = finder(&search.query) else { return false };
        let is_pattern = overterm_text::Finder::new(&search.query).is_ok();
        let ending = LineEnding::for_new_lines(&work.rope);
        let with = if is_pattern { template(&with, ending) } else { with };
        let changes =
            finder.replace_in_lines(&work.rope, first..last + 1, flags.contains('g'), &with);
        let Some(end) = changes.last().map(|change| change.range.start) else {
            self.say(format!("Pattern not found: {}", search.query.text));
            return false;
        };
        let more = changes.iter().map(|change| change.text.len()).sum();
        let rope = work.rope.clone();
        let text = Text::new(&rope);
        if self.fits(more, &text).is_none() {
            return false;
        }
        work.origin(text.line(changes[0].range.start).start);
        // A replacement may have ends of lines in it.
        let added: usize = changes.iter().map(|change| change.text.matches('\n').count()).sum();
        let line = text.number(end) + added;
        work.change(changes);
        let text = Text::new(&work.rope);
        work.at = text.first_non_blank(text.numbered(line));
        self.goal = None;
        true
    }
}

/// `/pattern/with/flags`, whose first letter is what is between them. One
/// after a backslash is itself.
fn parts(body: &str) -> [String; 3] {
    let mut parts = [String::new(), String::new(), String::new()];
    let mut chars = body.chars();
    let delimiter = chars.next();
    let mut part = 0;
    while let Some(char) = chars.next() {
        if Some(char) == delimiter && part < 2 {
            part += 1;
        } else if char == '\\' {
            match chars.next() {
                next if next == delimiter => parts[part].extend(next),
                next => {
                    parts[part].push('\\');
                    parts[part].extend(next);
                }
            }
        } else {
            parts[part].push(char);
        }
    }
    parts
}

/// Vim's `\1`, `&`, `\n` and `\r` as the finder has them.
fn template(with: &str, ending: &str) -> String {
    let mut out = String::new();
    let mut chars = with.chars();
    while let Some(char) = chars.next() {
        match char {
            '&' => out.push_str("${0}"),
            '$' => out.push_str("$$"),
            '\\' => match chars.next() {
                Some(digit @ '0'..='9') => out.push_str(&format!("${{{digit}}}")),
                Some('n' | 'r') => out.push_str(ending),
                Some('t') => out.push('\t'),
                Some('$') => out.push_str("$$"),
                Some('\\') | None => out.push_str("\\\\"),
                Some(other) => out.push(other),
            },
            char => out.push(char),
        }
    }
    out
}
