//! One line's blame (Swift's `LineBlame`): who last changed it, when, in
//! which commit — what the editor's status bar says for the caret's line.

use unicode_segmentation::UnicodeSegmentation;

#[derive(Debug, Clone, PartialEq)]
pub struct LineBlame {
    pub sha: String,
    pub author: String,
    /// Seconds since 1970.
    pub date: Option<f64>,
    pub summary: String,
}

/// `git blame` of one line (1-based) of `file`, a path relative to the
/// folder git runs in; `--` before it, so a file named like an option is a file.
pub fn arguments(file: &str, line: i64) -> Vec<String> {
    let line = line.max(1);
    ["blame", "--porcelain", "-L", &format!("{line},{line}"), "--", file]
        .map(str::to_owned)
        .to_vec()
}

/// The porcelain's first entry: its header's hash, then `author`,
/// `author-time` and `summary`. None for anything else.
pub fn parse(output: &str) -> Option<LineBlame> {
    let mut lines = crate::lines(output).into_iter();
    let sha = lines.next()?.split(' ').find(|it| !it.is_empty())?;
    if sha.chars().count() != 40 || !sha.chars().all(|it| it.is_ascii_hexdigit()) {
        return None;
    }
    let mut blame = LineBlame {
        sha: sha.to_owned(),
        author: String::new(),
        date: None,
        summary: String::new(),
    };
    for line in lines.take_while(|it| !it.starts_with('\t')) {
        if let Some(author) = line.strip_prefix("author ") {
            blame.author = author.to_owned();
        } else if let Some(seconds) = line.strip_prefix("author-time ").and_then(crate::double) {
            blame.date = Some(seconds);
        } else if let Some(summary) = line.strip_prefix("summary ") {
            blame.summary = summary.to_owned();
        }
    }
    Some(blame)
}

impl LineBlame {
    /// A line nobody committed yet: blame's all-zero hash.
    pub fn is_uncommitted(&self) -> bool {
        self.sha.chars().all(|it| it == '0')
    }

    /// What the status bar says: who, how long ago, the subject — cut to
    /// `limit` characters; a line not committed yet says so.
    pub fn said(&self, now: f64, limit: usize) -> String {
        if self.is_uncommitted() {
            return "Not committed yet".to_owned();
        }
        let when = self.date.map(|date| ago(date, now));
        let parts = [
            (!self.author.is_empty()).then_some(self.author.clone()),
            when,
            (!self.summary.is_empty()).then_some(self.summary.clone()),
        ];
        let text = parts.into_iter().flatten().collect::<Vec<_>>().join(" · ");
        if text.graphemes(true).count() > limit {
            let kept: String = text.graphemes(true).take(limit.saturating_sub(1)).collect();
            return kept + "…";
        }
        text
    }
}

/// "3 days ago", in English; numbers never localised.
pub fn ago(date: f64, now: f64) -> String {
    let seconds = (now - date).max(0.0);
    let units = [
        (365.0 * 86_400.0, "year"),
        (30.0 * 86_400.0, "month"),
        (7.0 * 86_400.0, "week"),
        (86_400.0, "day"),
        (3_600.0, "hour"),
        (60.0, "minute"),
    ];
    for (size, name) in units {
        if seconds >= size {
            let count = (seconds / size) as i64;
            return format!("{count} {name}{} ago", if count == 1 { "" } else { "s" });
        }
    }
    "just now".to_owned()
}

/// Overgit's search for a file's history: `path:`, the path quoted when it
/// holds a space.
pub fn history_query(path: &str) -> String {
    if path.contains(' ') { format!("path:\"{path}\"") } else { format!("path:{path}") }
}
