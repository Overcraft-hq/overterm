//! A unified diff as lines the panel colours and numbers.

/// What a line of a diff is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Meta,
    Hunk,
    Context,
    Added,
    Removed,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Meta => "meta",
            Kind::Hunk => "hunk",
            Kind::Context => "context",
            Kind::Added => "added",
            Kind::Removed => "removed",
        }
    }
}

/// One line, numbered in the old file, the new one, or both.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// Its line in the diff, from 0.
    pub id: usize,
    pub kind: Kind,
    /// Without its `+`, `-` or space.
    pub text: String,
    pub old: Option<i64>,
    pub new: Option<i64>,
}

/// Each line classified, numbered from its hunk's header; what comes before
/// the first hunk (`diff --git`, `index`, `---`/`+++`) is meta. At most
/// `limit` lines, and whether there was more.
pub fn parse(diff: &str, limit: usize) -> (Vec<Line>, bool) {
    let mut lines = Vec::new();
    let (mut old, mut new) = (0, 0);
    let mut in_hunk = false;
    // A CRLF diff splits at its CRLF too: one line, not the whole diff.
    let raw: Vec<&str> =
        diff.split('\n').map(|line| line.strip_suffix('\r').unwrap_or(line)).collect();
    for (i, text) in raw.iter().enumerate() {
        if lines.len() >= limit {
            return (lines, true);
        }
        if i == raw.len() - 1 && text.is_empty() {
            break;
        }
        let line =
            |kind, text: &str, old, new| Line { id: i, kind, text: text.to_owned(), old, new };
        let rest = || text.chars().skip(1).collect::<String>();
        if text.starts_with("@@") {
            in_hunk = true;
            (old, new) = hunk_starts(text);
            lines.push(line(Kind::Hunk, text, None, None));
        } else if !in_hunk || text.starts_with("diff --git") {
            in_hunk = false;
            lines.push(line(Kind::Meta, text, None, None));
        } else if text.starts_with('+') {
            lines.push(line(Kind::Added, &rest(), None, Some(new)));
            new += 1;
        } else if text.starts_with('-') {
            lines.push(line(Kind::Removed, &rest(), Some(old), None));
            old += 1;
        } else if text.starts_with('\\') {
            // "\ No newline at end of file"
            lines.push(line(Kind::Meta, text, None, None));
        } else {
            lines.push(line(Kind::Context, &rest(), Some(old), Some(new)));
            old += 1;
            new += 1;
        }
    }
    (lines, false)
}

/// `@@ -12,7 +12,9 @@ func x()` → (12, 12); 1 where a start can't be read.
pub fn hunk_starts(header: &str) -> (i64, i64) {
    let start = |marker: char| {
        let Some(at) = header.find(marker) else { return 1 };
        let digits: String =
            header[at + marker.len_utf8()..].chars().take_while(|c| c.is_ascii_digit()).collect();
        digits.parse().unwrap_or(1)
    };
    (start('-'), start('+'))
}
