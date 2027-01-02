//! How a file indents and ends its lines, told from the file itself.

use ropey::Rope;

/// What one level of indentation is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IndentStyle {
    Tabs,
    Spaces(usize),
}

/// Past this many indented lines, or this many bytes, the answer stays.
const MAX_INDENTED_LINES: usize = 1000;
const MAX_READ: usize = 1 << 20;

impl IndentStyle {
    pub fn unit(self) -> String {
        match self {
            Self::Tabs => "\t".into(),
            Self::Spaces(count) => " ".repeat(count),
        }
    }

    /// One level in columns.
    pub fn width(self, tab_width: usize) -> usize {
        match self {
            Self::Tabs => tab_width,
            Self::Spaces(count) => count,
        }
    }

    /// Tabs when more lines start with one than with spaces; else the step
    /// most seen from one line's indentation to the next one's (VS Code's
    /// guess). A single space is a doc comment's ` *`, not a level. With
    /// nothing indented: tabs for Go and Makefiles, else four spaces.
    pub fn detect(text: &Rope, language: Option<&str>) -> Self {
        let mut tab_lines = 0;
        let mut space_lines = 0;
        let mut steps = [0usize; 9];
        let mut previous: Option<usize> = None;
        // The line being read: its spaces, and tabs, until its first other
        // byte; None once that was seen.
        let mut indent = Some((0usize, 0usize, false));
        for byte in text.bytes().take(MAX_READ) {
            if byte == b'\n' {
                indent = Some((0, 0, false));
                continue;
            }
            let Some((spaces, tabs, tab_first)) = indent else { continue };
            match byte {
                b' ' => indent = Some((spaces + 1, tabs, tab_first)),
                b'\t' => indent = Some((spaces, tabs + 1, tab_first || spaces == 0)),
                b'\r' => indent = None,
                _ => {
                    indent = None;
                    if tab_first {
                        tab_lines += 1;
                        previous = None;
                    } else if tabs == 0 {
                        space_lines += usize::from(spaces >= 2);
                        if spaces != 1 {
                            let step = previous.map_or(0, |previous| spaces.abs_diff(previous));
                            if (2..=8).contains(&step) {
                                steps[step] += 1;
                            }
                            previous = Some(spaces);
                        }
                    }
                    if tab_lines + space_lines >= MAX_INDENTED_LINES {
                        break;
                    }
                }
            }
        }
        if tab_lines == 0 && space_lines == 0 {
            return match language {
                Some("go" | "make") => Self::Tabs,
                _ => Self::Spaces(4),
            };
        }
        if tab_lines > space_lines {
            return Self::Tabs;
        }
        // The smaller of two as common: 2 and 4 seen as often is a file of 2
        // that closes two levels at once.
        let most = steps.iter().copied().max().unwrap_or(0);
        let step = steps.iter().position(|count| *count == most && most > 0);
        Self::Spaces(step.unwrap_or(4))
    }
}

/// How a file ends its lines, for the status bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineEnding {
    Lf,
    CrLf,
    Mixed,
}

impl LineEnding {
    pub fn name(self) -> &'static str {
        match self {
            Self::Lf => "LF",
            Self::CrLf => "CRLF",
            Self::Mixed => "Mixed",
        }
    }

    /// None: no line ends. Only the start is read: every move of the caret
    /// may ask.
    pub fn of(text: &Rope) -> Option<Self> {
        let (mut lf, mut crlf) = (false, false);
        let mut previous = 0;
        for byte in text.bytes().take(1 << 16) {
            if byte == b'\n' {
                if previous == b'\r' { crlf = true } else { lf = true }
            }
            if lf && crlf {
                return Some(Self::Mixed);
            }
            previous = byte;
        }
        match (lf, crlf) {
            (true, _) => Some(Self::Lf),
            (_, true) => Some(Self::CrLf),
            _ => None,
        }
    }

    /// What a new line is ended with here: as the first one is.
    pub fn for_new_lines(text: &Rope) -> &'static str {
        let first = crate::lines::Scanner(text).numbered(0);
        if first.end - first.text_end == 2 { "\r\n" } else { "\n" }
    }
}
