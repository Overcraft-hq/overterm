//! Blocks of code between ``` or ~~~, which are left alone, and those that a
//! person can run.

use std::ops::Range;

use overterm_text::Rope;

/// A block being read, line by line.
#[derive(Debug, Default)]
pub(crate) struct Fences {
    open: Option<Open>,
}

#[derive(Debug)]
struct Open {
    sign: u8,
    length: usize,
    /// In a quote, whose end is its end too.
    is_quoted: bool,
}

/// What a line is to the blocks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Line {
    /// In none.
    Text,
    /// In none; and the quote that held one ended before it.
    After,
    Opening,
    Inside,
    Closing,
}

impl Fences {
    /// Goes past one line, given without its ending.
    pub fn line(&mut self, line: &str) -> Line {
        let is_quoted = line.trim_start().starts_with('>');
        let mut is_after = false;
        if let Some(open) = &self.open {
            if !open.is_quoted || is_quoted {
                let inside = if open.is_quoted { unquoted(line) } else { line }.trim();
                let is_sign = |byte| byte == open.sign;
                if inside.len() >= open.length && inside.bytes().all(is_sign) {
                    self.open = None;
                    return Line::Closing;
                }
                return Line::Inside;
            }
            self.open = None;
            is_after = true;
        }
        if let Some((sign, length)) = marks(unquoted(line)) {
            self.open = Some(Open { sign, length, is_quoted });
            // One quote's end and another's start are two lines apart.
            return Line::Opening;
        }
        if is_after { Line::After } else { Line::Text }
    }

    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }
}

/// The sign that opens a block, and how many of it there are. ```` ```a``` ````
/// on one line is code between backticks.
fn marks(line: &str) -> Option<(u8, usize)> {
    let sign = *line.as_bytes().first().filter(|byte| matches!(byte, b'`' | b'~'))?;
    let length = line.bytes().take_while(|byte| *byte == sign).count();
    let is_block = length >= 3 && !(sign == b'`' && line[length..].contains('`'));
    is_block.then_some((sign, length))
}

/// A line without the `>`s before it.
pub(crate) fn unquoted(line: &str) -> &str {
    line.trim_start_matches(|char: char| char == '>' || char.is_whitespace())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeBlock<'a> {
    /// The line it opens on, from 0.
    pub line: usize,
    /// The first word after its marks, as it is written.
    pub language: &'a str,
    /// What is between its first and last lines.
    pub body: Range<usize>,
    /// All of it.
    pub range: Range<usize>,
}

/// The blocks of a note, in order. One that is never closed runs to the end.
pub fn blocks(text: &str) -> Vec<CodeBlock<'_>> {
    let mut blocks: Vec<CodeBlock<'_>> = Vec::new();
    let mut fences = Fences::default();
    let mut at = 0;
    for (number, whole) in text.split_inclusive('\n').enumerate() {
        let line = whole.trim_end_matches(['\n', '\r']);
        let end = at + whole.len();
        match fences.line(line) {
            Line::Opening => {
                let info = unquoted(line).trim_start_matches(['`', '~']);
                let language = info.split_whitespace().next().unwrap_or_default();
                blocks.push(CodeBlock { line: number, language, body: end..end, range: at..end });
            }
            Line::Inside => {
                if let Some(block) = blocks.last_mut() {
                    block.body.end = end;
                    block.range.end = end;
                }
            }
            Line::Closing => {
                if let Some(block) = blocks.last_mut() {
                    block.range.end = end;
                }
            }
            Line::Text | Line::After => {}
        }
        at = end;
    }
    blocks
}

/// Whether the line that starts at `at` is in a block: `/` is a path there,
/// and Return makes no list.
pub fn is_in_block(text: &Rope, at: usize) -> bool {
    let before = text.slice(..at).to_string();
    let mut fences = Fences::default();
    for line in before.lines() {
        fences.line(line);
    }
    fences.is_open()
}

/// What running a block types into a terminal; None when it isn't a shell's.
/// Of a `console` block, whose output is there too, only the lines after `$ `.
pub fn command(text: &str, block: &CodeBlock<'_>) -> Option<String> {
    let body = &text[block.body.clone()];
    let command = match &*block.language.to_ascii_lowercase() {
        "bash" | "sh" | "zsh" | "shell" => body.replace("\r\n", "\n"),
        "console" | "shell-session" => {
            let typed = body.lines().filter_map(|line| line.trim().strip_prefix("$ "));
            typed.collect::<Vec<_>>().join("\n")
        }
        _ => return None,
    };
    let command = command.trim();
    (!command.is_empty()).then(|| command.to_owned())
}

/// The command of the block that opens on `line`.
pub fn command_opening_at(text: &str, line: usize) -> Option<String> {
    command(text, blocks(text).iter().find(|block| block.line == line)?)
}

/// The command of the block that `line` is in, its first and last lines too.
pub fn command_around(text: &str, line: usize) -> Option<String> {
    let blocks = blocks(text);
    let block = blocks.iter().rfind(|block| block.line <= line)?;
    let lines = text[block.range.clone()].lines().count();
    if line < block.line + lines { command(text, block) } else { None }
}
