//! What an agent's session came to, as a note of the vault: what it was asked, the branch,
//! its commits and changed files, and what it cost. The branch's note links to it.
//!
//! What it says is gathered by the caller; nothing here reads anything.

use jiff::ZonedDateTime;

use crate::append::ending;
use crate::dates;
use crate::names;
use crate::obsidian::Settings;
use crate::parser;
use crate::rename;
use crate::work;
use crate::writing::yaml_word;

/// The folder of the vault that has them.
pub const SESSIONS: &str = "Sessions";

/// How many commits it names at most: a long branch's whole history is git's.
pub const COMMITS: usize = 100;
const FILES: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    pub path: String,
    pub change: Change,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// Lines that it gained and lost.
    Lines(u64, u64),
    Binary,
    /// Git doesn't have it yet.
    New,
}

/// What it was counted against, and what was done since.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Work {
    /// `origin/main`; None where no base was found.
    pub base: Option<String>,
    /// The newest first, each by its short name and its subject; no more than [`COMMITS`].
    pub commits: Vec<(String, String)>,
    /// How many there are.
    pub count: usize,
    /// None: git didn't say.
    pub files: Option<Vec<File>>,
}

/// What it cost, by the agent's own log.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum Cost {
    #[default]
    NoAgent,
    /// That agent's log isn't read.
    NotRead,
    NotFound,
    Read {
        /// At list prices. None: no price is known.
        dollars: Option<f64>,
        /// Some of the tokens are of a model without a price.
        is_partly: bool,
        /// `1.2M`
        tokens: String,
        models: Vec<String>,
    },
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Session {
    pub repository: String,
    pub branch: String,
    /// As people write where it is.
    pub checkout: String,
    /// What the agent was asked. Empty where that isn't known.
    pub task: String,
    pub agent: Option<String>,
    /// The conversation, by its name.
    pub conversation: Option<String>,
    /// `#12 (open)`
    pub pull_request: Option<String>,
    pub work: Work,
    pub cost: Cost,
}

impl Session {
    /// Its folder and its name, without a number for one that is taken.
    pub fn place(&self, at: &ZonedDateTime) -> (String, String) {
        let branch = work::branch_path(&self.repository, &self.branch);
        let folder = names::folder(&branch).replacen(work::BRANCHES, SESSIONS, 1);
        let name = names::without_md(names::name(&branch));
        (folder, format!("{name} {}", dates::moment(at, "YYYY-MM-DD HHmm")))
    }

    pub fn text(&self, at: &ZonedDateTime, settings: &Settings) -> String {
        let mut out = "---\n".to_owned();
        let known = [
            ("repo", Some(&self.repository)),
            ("branch", Some(&self.branch)),
            ("checkout", Some(&self.checkout)),
            ("agent", self.agent.as_ref()),
            ("session", self.conversation.as_ref()),
        ];
        for (name, value) in known {
            if let Some(value) = value {
                out += &format!("{name}: {}\n", yaml_word(value));
            }
        }
        out += &format!("saved: {}\ntags: [session]\n---\n", dates::moment(at, "YYYY-MM-DD HH:mm"));
        out += &format!("# {}\n\n", self.title());

        let note = work::branch_path(&self.repository, &self.branch);
        out += &format!("Branch {}", link(&note, &self.branch, settings));
        if let Some(base) = &self.work.base {
            out += &format!(" from {}", code(base));
        }
        if let Some(it) = &self.pull_request {
            out += &format!(" · pull request {it}");
        }

        out += "\n\n## Task\n\n";
        match self.task.trim() {
            "" => out += "_No task text was kept for this worktree._\n",
            task => out.extend(task.lines().map(|line| format!("> {line}\n"))),
        }
        out += "\n## Commits\n\n";
        out += &self.work.commits();
        out += "\n## Changed files\n\n";
        out += &self.work.files();
        out += "\n## Cost\n\n";
        out + &self.cost()
    }

    /// What was asked first, else the branch.
    fn title(&self) -> &str {
        const LONGEST: usize = 80;
        let first = self.task.lines().map(str::trim).find(|it| !it.is_empty());
        first.map_or(&self.branch, |it| names::cut(it, LONGEST))
    }

    fn cost(&self) -> String {
        let agent = self.agent.as_deref().unwrap_or("agent");
        match &self.cost {
            Cost::NoAgent => "_No agent was found in this tab._\n".to_owned(),
            Cost::NotRead => format!("_What {agent} uses isn’t read here._\n"),
            Cost::NotFound => format!("_No log of {agent} was found for this folder._\n"),
            Cost::Read { dollars, is_partly, tokens, models } => {
                let dollars = dollars.map(|it| {
                    let least = if *is_partly { "at least " } else { "" };
                    format!("≈ {least}${it:.2} at list prices")
                });
                let models = models.iter().map(|it| code(it));
                let parts = dollars.into_iter().chain([format!("{tokens} tokens")]).chain(models);
                let parts = parts.collect::<Vec<_>>().join(" · ");
                format!("{parts}\n\n_An estimate from the agent’s own log, not your bill._\n")
            }
        }
    }

    /// The line that the branch's note gets for the one at `path`.
    pub fn line(&self, path: &str, at: &ZonedDateTime, settings: &Settings) -> String {
        let link = link(path, &dates::moment(at, "YYYY-MM-DD HH:mm"), settings);
        let agent = self.agent.as_ref().map(|it| format!("{it} · ")).unwrap_or_default();
        let files = self.work.files.as_ref().map(|it| format!(" · {}", count(it.len(), "file")));
        let commits = count(self.work.count, "commit");
        format!("- {link} — {agent}{commits}{}", files.unwrap_or_default())
    }
}

impl Work {
    fn commits(&self) -> String {
        let Some(base) = &self.base else {
            return "_No base to count commits against._\n".to_owned();
        };
        if self.commits.is_empty() {
            return format!("_None since {}._\n", code(base));
        }
        let line = |(name, subject): &(String, String)| format!("- {} {subject}\n", code(name));
        let mut out: String = self.commits.iter().map(line).collect();
        let more = self.count.saturating_sub(self.commits.len());
        if more > 0 {
            out += &format!("- … and {more} more\n");
        }
        out
    }

    fn files(&self) -> String {
        let Some(files) = &self.files else {
            return "_Git didn’t say which._\n".to_owned();
        };
        if files.is_empty() {
            return "_No file changed._\n".to_owned();
        }
        let lines = files.iter().filter_map(|it| match it.change {
            Change::Lines(added, removed) => Some((added, removed)),
            Change::Binary | Change::New => None,
        });
        let (added, removed) = lines.fold((0, 0), |sum, it| (sum.0 + it.0, sum.1 + it.1));
        let base = self.base.as_ref().map_or("HEAD".to_owned(), |it| code(it));
        let count = count(files.len(), "file");
        let mut out = format!(
            "{count} · +{added} −{removed} against {base}, uncommitted changes included\n\n"
        );
        for file in files.iter().take(FILES) {
            let change = match file.change {
                Change::Lines(added, removed) => format!("+{added} −{removed}"),
                Change::Binary => "(binary)".to_owned(),
                Change::New => "(new, not committed)".to_owned(),
            };
            out += &format!("- {} {change}\n", code(&file.path));
        }
        if files.len() > FILES {
            out += &format!("- … and {} more\n", files.len() - FILES);
        }
        out
    }
}

/// `line` at the end of what is under the note's heading "Sessions", which is made at its
/// end where there is none.
pub fn linked(note: &str, line: &str) -> String {
    let ending = ending(note);
    let headings = parser::parse(note).headings;
    let is_it = |it: &parser::Heading| it.level == 2 && it.text.eq_ignore_ascii_case("sessions");
    let Some(at) = headings.iter().position(is_it) else {
        let kept = note.trim_end();
        let gap = if kept.is_empty() { String::new() } else { ending.repeat(2) };
        return format!("{kept}{gap}## Sessions{ending}{ending}{line}{ending}");
    };
    let heading = headings[at].range.clone();
    let next = headings[at + 1..].iter().find(|it| it.level <= 2);
    let (above, below) = note.split_at(next.map_or(note.len(), |it| it.range.start));
    let kept = above.trim_end();
    let gap = if kept.len() <= heading.end { ending.repeat(2) } else { ending.to_owned() };
    let gap_below = match below {
        "" => ending.to_owned(),
        _ => ending.repeat(2),
    };
    format!("{kept}{gap}{line}{gap_below}{below}")
}

/// A link to a note of the vault by its whole path, as the vault writes links. One in
/// brackets can't have a `#` in its path.
fn link(path: &str, says: &str, settings: &Settings) -> String {
    let says = says.replace('|', "-").replace('[', "(").replace(']', ")");
    if settings.markdown_links || path.contains('#') {
        return format!("[{says}]({})", rename::escaped(path));
    }
    format!("[[{}|{says}]]", names::without_md(path))
}

/// Between backticks, which can't be in it.
fn code(text: &str) -> String {
    format!("`{}`", text.replace('`', "'").replace(['\n', '\r'], " "))
}

fn count(number: usize, what: &str) -> String {
    if number == 1 { format!("1 {what}") } else { format!("{number} {what}s") }
}
