//! What `/` at the start of a line offers to put there.

use jiff::ZonedDateTime;

use crate::dates;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    pub label: &'static str,
    /// What it puts there, said in short.
    pub detail: String,
    /// Put in place of `/` and what was typed after it.
    pub text: String,
    /// Where the caret goes in `text`.
    pub caret: usize,
    words: &'static [&'static str],
}

/// `$0` is the caret.
const COMMANDS: [(&str, &str, &str, &[&str]); 21] = [
    ("Heading 1", "#", "# $0", &["h1", "title"]),
    ("Heading 2", "##", "## $0", &["h2"]),
    ("Heading 3", "###", "### $0", &["h3"]),
    ("Task", "- [ ]", "- [ ] $0", &["todo", "checkbox"]),
    ("Bullet List", "-", "- $0", &["list", "ul"]),
    ("Numbered List", "1.", "1. $0", &["ol", "ordered"]),
    ("Quote", ">", "> $0", &["blockquote"]),
    ("Callout", "> [!note]", "> [!note] $0\n> ", &["admonition", "info", "warning", "tip"]),
    ("Code Block", "```", "```\n$0\n```", &["fence", "pre"]),
    (
        "Runnable Shell Block",
        "▶ Run in terminal",
        "```bash\n$0\n```",
        &["run", "bash", "shell", "runbook"],
    ),
    ("Table", "| |", "| $0 |  |\n| --- | --- |\n|  |  |", &["grid"]),
    (
        "Notes Table",
        "from properties",
        "```dataview\nTABLE $0\nFROM \"\"\nSORT file.name ASC\n```",
        &["dataview", "query", "base", "properties"],
    ),
    ("Divider", "---", "---\n$0", &["hr", "rule", "line"]),
    ("Link to Note", "[[ ]]", "[[$0]]", &["wikilink"]),
    ("Math Block", "$$", "$$\n$0\n$$", &["latex", "equation"]),
    ("Bold", "**", "**$0**", &["strong"]),
    ("Italic", "_", "_$0_", &["emphasis"]),
    ("Highlight", "==", "==$0==", &["mark"]),
    ("Strikethrough", "~~", "~~$0~~", &["strike"]),
    ("Today’s Date", "YYYY-MM-DD", "YYYY-MM-DD", &["date", "today"]),
    ("Time", "HH:mm", "HH:mm", &["now", "clock"]),
];

/// Those `typed` finds, a word that begins with it first; all for nothing.
pub fn commands(typed: &str, now: &ZonedDateTime) -> Vec<Command> {
    let typed = typed.to_lowercase();
    let mut begins = Vec::new();
    let mut holds = Vec::new();
    for (label, detail, text, words) in COMMANDS {
        let is_date = matches!(label, "Today’s Date" | "Time");
        let said = |text: &str| if is_date { dates::moment(now, text) } else { text.to_owned() };
        let text = said(text);
        let caret = text.find("$0").unwrap_or(text.len());
        let command =
            Command { label, detail: said(detail), text: text.replacen("$0", "", 1), caret, words };
        let name = label.to_lowercase();
        let mut all = words.iter().copied().chain([&*name]);
        if name.split(' ').chain(all.clone()).any(|word| word.starts_with(&typed)) {
            begins.push(command);
        } else if all.any(|word| word.contains(&typed)) {
            holds.push(command);
        }
    }
    begins.append(&mut holds);
    begins
}
