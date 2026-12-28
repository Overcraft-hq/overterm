//! Which pods, containers and lines a merged log takes: regular expressions over their
//! names and words, whatever the case, as stern has them.

use overterm_logs::line::LogLine;
use regex::{Regex, RegexBuilder};

use super::Key;

/// What each is called, and one as an example. An empty one takes everything.
pub const PARTS: [(&str, &str); 5] = [
    ("Pods", "web-.*"),
    ("Pods left out", "canary"),
    ("Containers", "app|worker"),
    ("Lines", "error|timeout"),
    ("Lines left out", "healthz"),
];

#[derive(Clone, Debug, Default)]
pub struct Filter {
    words: [String; 5],
    parts: [Option<Regex>; 5],
}

/// `None` where it is no expression, or a larger one than anybody types.
pub fn expression(words: &str) -> Option<Regex> {
    RegexBuilder::new(words).case_insensitive(true).size_limit(1 << 20).build().ok()
}

impl Filter {
    pub fn new(words: [String; 5]) -> Result<Self, String> {
        let mut parts = [const { None }; 5];
        for (at, words) in words.iter().enumerate().filter(|it| !it.1.is_empty()) {
            let not = || format!("{}: not a regular expression", PARTS[at].0);
            parts[at] = Some(expression(words).ok_or_else(not)?);
        }
        Ok(Self { words, parts })
    }

    pub fn words(&self) -> &[String; 5] {
        &self.words
    }

    /// How many of them pick something.
    pub fn count(&self) -> usize {
        self.parts.iter().flatten().count()
    }

    fn has(&self, part: usize, text: &str) -> Option<bool> {
        self.parts[part].as_ref().map(|it| it.is_match(text))
    }

    /// By a pod's name: it is followed when it matches `Pods`, and not `Pods left out`.
    pub fn takes_pod(&self, name: &str) -> bool {
        self.has(0, name) != Some(false) && self.has(1, name) != Some(true)
    }

    pub fn takes_container(&self, name: &str) -> bool {
        self.has(2, name) != Some(false)
    }

    pub(super) fn takes(&self, key: &Key) -> bool {
        self.takes_pod(&key.pod) && self.takes_container(&key.container)
    }

    /// By its message, and what else a line of JSON says, as the pane shows them.
    pub fn takes_line(&self, line: &LogLine) -> bool {
        if self.parts[3].is_none() && self.parts[4].is_none() {
            return true;
        }
        let fields: Vec<_> = line.fields.iter().map(|(key, it)| format!("{key}={it}")).collect();
        let text = match fields.is_empty() {
            true => line.message.clone(),
            false => format!("{}  {}", line.message, fields.join(" ")),
        };
        self.has(3, &text) != Some(false) && self.has(4, &text) != Some(true)
    }
}
