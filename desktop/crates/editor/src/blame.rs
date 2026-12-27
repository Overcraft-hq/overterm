//! Who last changed which line, as `git blame --porcelain` prints it: its text
//! in, lines out. Nothing runs here and nothing is of the editor, so that
//! whatever else needs a blame can have this file as it is.

use std::collections::HashMap;
use std::sync::Arc;

/// What a line's last change was made in.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Commit {
    /// All zeros for what nobody committed yet.
    pub id: String,
    pub author: String,
    /// When its author made it, in seconds since 1970.
    pub time: Option<i64>,
    /// The first line of what it says.
    pub summary: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// From 0, in the text that was asked about.
    pub line: usize,
    pub commit: Arc<Commit>,
}

/// The lines in the order printed. What isn't as git prints it ends them; one
/// cut short isn't among them.
pub fn read(printed: &str) -> Vec<Line> {
    let mut commits: HashMap<&str, Commit> = HashMap::new();
    let mut lines: Vec<(usize, &str)> = Vec::new();
    // Which line the words are about, until its text comes.
    let mut about: Option<(usize, &str)> = None;
    for words in printed.split('\n') {
        let Some((_, id)) = about else {
            let Some(one) = header(words) else { break };
            commits
                .entry(one.1)
                .or_insert_with(|| Commit { id: one.1.into(), ..Commit::default() });
            about = Some(one);
            continue;
        };
        if words.starts_with('\t') {
            lines.extend(about.take());
            continue;
        }
        // Said of a commit only once.
        let Some(commit) = commits.get_mut(id) else { break };
        match words.split_once(' ') {
            Some(("author", name)) => name.clone_into(&mut commit.author),
            Some(("author-time", time)) => commit.time = time.parse().ok(),
            Some(("summary", summary)) => summary.clone_into(&mut commit.summary),
            _ => {}
        }
    }
    let commits: HashMap<_, _> =
        commits.into_iter().map(|(id, commit)| (id, Arc::new(commit))).collect();
    let whole = |(line, id): (usize, &str)| Some(Line { line, commit: commits.get(id)?.clone() });
    lines.into_iter().filter_map(whole).collect()
}

/// `<id> <line there> <line here> [<how many follow>]`, the lines from 1.
fn header(words: &str) -> Option<(usize, &str)> {
    let mut words = words.split(' ');
    let id = words.next()?;
    let is_id = matches!(id.len(), 40 | 64) && id.bytes().all(|byte| byte.is_ascii_hexdigit());
    let line: usize = words.nth(1)?.parse().ok()?;
    is_id.then_some((line.checked_sub(1)?, id))
}

impl Commit {
    pub fn is_made(&self) -> bool {
        self.id.bytes().any(|byte| byte != b'0')
    }

    /// Its name as short as a person writes it.
    pub fn short(&self) -> &str {
        self.id.get(..8).unwrap_or(&self.id)
    }

    /// "Ada Byte · 3 days ago · Fix the login redirect".
    pub fn said(&self, now: i64) -> String {
        if !self.is_made() {
            return "Not committed yet".into();
        }
        let when = self.time.map(|time| ago(now.saturating_sub(time)));
        let parts = [&self.author, &when.unwrap_or_default(), &self.summary];
        let parts = parts.map(|part| part.trim()).into_iter().filter(|part| !part.is_empty());
        parts.collect::<Vec<_>>().join(" · ")
    }
}

/// "3 days ago"; what is still to come, by a clock that is wrong, is now.
fn ago(seconds: i64) -> String {
    const DAY: i64 = 86_400;
    let units = [
        (365 * DAY, "year"),
        (30 * DAY, "month"),
        (7 * DAY, "week"),
        (DAY, "day"),
        (3_600, "hour"),
        (60, "minute"),
    ];
    let Some((size, name)) = units.into_iter().find(|(size, _)| seconds >= *size) else {
        return "just now".into();
    };
    let count = seconds / size;
    format!("{count} {name}{} ago", if count == 1 { "" } else { "s" })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONE: &str = "3f2a9c1e0b7d4a6f8e2c1b0a9d8e7f6a5b4c3d2e";
    const OTHER: &str = "a81f0c55d6e7f8091a2b3c4d5e6f708192a3b4c5";

    /// Three lines, the first and the last of one commit.
    fn printed() -> String {
        format!(
            "{ONE} 12 12 1\nauthor Ada Byte\nauthor-mail <ada@example.test>\n\
             author-time 1764000000\nauthor-tz +0000\ncommitter Bob\n\
             committer-time 1764000001\nsummary Fix the login redirect\n\
             filename src/auth.rs\n\tlet redirect = url;\n\
             {OTHER} 7 13 1\nauthor \nauthor-time then\nsummary author of ş · 1\nboundary\n\
             filename a b\n\t\tauthor Nobody\n\
             {ONE} 40 14 1\n\t\n"
        )
    }

    #[test]
    fn lines_and_their_commits() {
        let lines = read(&printed());
        let of = |line: &Line| (line.line, line.commit.id.clone(), line.commit.author.clone());
        let all: Vec<_> = lines.iter().map(of).collect();
        let ada = |line| (line, ONE.to_owned(), "Ada Byte".to_owned());
        assert_eq!(all, [ada(11), (12, OTHER.into(), String::new()), ada(13)]);
        assert_eq!(lines[0].commit.time, Some(1_764_000_000));
        assert_eq!(lines[0].commit.summary, "Fix the login redirect");
        assert!(Arc::ptr_eq(&lines[0].commit, &lines[2].commit));
        assert_eq!((lines[1].commit.time, &*lines[1].commit.summary), (None, "author of ş · 1"));
    }

    #[test]
    fn whatever_else_is_printed_is_none() {
        for printed in ["", "\n", "fatal: no such path 'x' in HEAD\n", "3f2a 1 1 1\n\tx\n"] {
            assert_eq!(read(printed), []);
        }
        // From 1, so there is none.
        assert_eq!(read(&format!("{ONE} 0 0 1\n\tx\n")), []);
        let whole = printed();
        for cut in (0..whole.len()).filter(|cut| whole.is_char_boundary(*cut)) {
            let lines = read(&whole[..cut]);
            assert_eq!(lines[..], read(&whole)[..lines.len()], "cut at {cut}");
        }
        // A repository's names may be longer.
        let long = "0".repeat(64);
        let lines = read(&format!("{long} 1 1 1\nauthor Not Committed Yet\n\tx\n"));
        assert_eq!(lines[0].commit.said(0), "Not committed yet");
    }

    #[test]
    fn as_it_is_said() {
        let commit = read(&printed())[0].commit.clone();
        let at = |later: i64| commit.said(1_764_000_000 + later);
        assert_eq!(at(3 * 86_400 + 60), "Ada Byte · 3 days ago · Fix the login redirect");
        assert_eq!(commit.short(), "3f2a9c1e");
        let nameless = Commit { author: " ".into(), time: None, ..(*commit).clone() };
        assert_eq!(nameless.said(0), "Fix the login redirect");
        let said = [-5, 0, 59, 60, 3_600, 7_300, 86_400, 8 * 86_400, 45 * 86_400, 400 * 86_400];
        assert_eq!(
            said.map(ago),
            [
                "just now",
                "just now",
                "just now",
                "1 minute ago",
                "1 hour ago",
                "2 hours ago",
                "1 day ago",
                "1 week ago",
                "1 month ago",
                "1 year ago"
            ]
        );
    }
}
