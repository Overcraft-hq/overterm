//! The notes Overterm makes about the work: a branch's, a pull request's
//! review, and what an agent asks to add.
//!
//! A checkout is given as it is shown, `~/code/app`.

use std::collections::BTreeMap;

use jiff::{Timestamp, ZonedDateTime};
use serde_json::Value as Json;

use crate::dates;
use crate::index::Index;
use crate::names;
use crate::obsidian::Settings;
use crate::parser::{self, Note};
use crate::sections;
use crate::template;
use crate::vault::name_problem;
use crate::writing::yaml_word;
use crate::yaml::Value;

/// A name that is one part of a path, on every system.
fn part(name: &str) -> String {
    name.trim().replace(['/', ':', '\\', '<', '>', '"', '|', '?', '*'], "-")
}

/// Text in quotes on a property's one line, whatever is in it.
fn quoted(text: &str) -> String {
    let line = text.replace(['\n', '\r', '\t', '\u{2028}', '\u{2029}', '\u{85}'], " ");
    Json::from(line.replace(char::is_control, "")).to_string()
}

// A branch's note

/// The folder of the vault that has them.
pub const BRANCHES: &str = "Branches";

/// `Branches/<repository>/<branch>.md`: found again from any tab on it.
pub fn branch_path(repository: &str, branch: &str) -> String {
    format!("{BRANCHES}/{}/{}.md", part(repository), part(branch))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Branch<'a> {
    pub repository: &'a str,
    pub branch: &'a str,
    pub checkout: &'a str,
}

impl Branch<'_> {
    /// What its note first says: the vault's own template with `{{branch}}`,
    /// `{{repo}}` and `{{checkout}}` filled in, and what every template has,
    /// `{{title}}` being the branch; without one, its properties and title.
    pub fn text(&self, template: Option<&str>, at: &ZonedDateTime, settings: &Settings) -> String {
        let Some(template) = template else {
            let (branch, checkout) = (yaml_word(self.branch), yaml_word(self.checkout));
            return format!(
                "---\nrepo: {}\nbranch: {branch}\ncheckout: {checkout}\ncreated: {}\ntags: [branch]\n---\n# {}\n\n\n",
                yaml_word(self.repository),
                dates::moment(at, "YYYY-MM-DD"),
                self.branch
            );
        };
        let filled = template::fill(template, |name, format| {
            let said = match name {
                "branch" => self.branch,
                "repo" => self.repository,
                "checkout" => self.checkout,
                _ => return None,
            };
            format.is_none().then(|| said.to_owned())
        });
        template::apply(&filled, self.branch, at, settings)
    }
}

/// What is still to be done in a note.
pub fn open_tasks(note: &Note) -> impl Iterator<Item = &str> {
    note.tasks.iter().filter(|task| !task.is_done()).map(|task| &*task.text)
}

/// The notes branches have, each with the tasks open in it.
pub fn branch_notes(index: &Index) -> BTreeMap<&str, Vec<&str>> {
    let notes = index.notes().filter(|path| path.starts_with("Branches/"));
    let open = |path| index.note(path).into_iter().flat_map(open_tasks).collect();
    notes.map(|path| (path, open(path))).collect()
}

/// `Branch note — 3 open tasks`.
pub fn branch_mark(open: usize) -> String {
    match open {
        0 => "Branch note — open it".to_owned(),
        1 => "Branch note — 1 open task".to_owned(),
        open => format!("Branch note — {open} open tasks"),
    }
}

/// The most of a branch's note that an agent is offered as its first words.
pub const BRIEF: usize = 8_000;

/// What a branch's note says to an agent that begins on it: what is under its
/// heading "Brief", else all but its properties and its title.
pub fn brief(text: &str) -> &str {
    let note = parser::parse(text);
    let is_brief = |heading: &&parser::Heading| heading.text.eq_ignore_ascii_case("brief");
    let brief = match note.headings.iter().position(|heading| is_brief(&heading)) {
        Some(at) => {
            let heading = &note.headings[at];
            let next = note.headings[at + 1..].iter().find(|next| next.level <= heading.level);
            &text[heading.range.end..next.map_or(text.len(), |next| next.range.start)]
        }
        None => {
            let body = note.front_matter.as_ref().map_or(0, |front| front.range.end);
            let title = note.headings.first().filter(|title| {
                title.level == 1 && text[body..title.range.start].trim().is_empty()
            });
            &text[title.map_or(body, |title| title.range.end)..]
        }
    };
    names::cut(brief.trim(), BRIEF)
}

// A pull request's

/// What `gh` says of a pull request.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PullRequest {
    pub number: u64,
    pub title: String,
    pub url: String,
    pub author: Option<String>,
    pub base: Option<String>,
    pub head: Option<String>,
    pub files: Vec<String>,
}

impl PullRequest {
    /// What to ask `gh pr view --json` for.
    pub const FIELDS: &str = "number,title,url,author,baseRefName,headRefName,files";

    /// `gh`'s answer; None when it isn't one.
    pub fn read(json: &[u8]) -> Option<Self> {
        let json: Json = serde_json::from_slice(json).ok()?;
        let text = |value: &Json| value.as_str().map(str::to_owned);
        let files = json["files"].as_array().into_iter().flatten();
        Some(Self {
            number: json["number"].as_u64()?,
            title: text(&json["title"])?,
            url: text(&json["url"])?,
            author: text(&json["author"]["login"]),
            base: text(&json["baseRefName"]),
            head: text(&json["headRefName"]),
            files: files.filter_map(|file| text(&file["path"])).collect(),
        })
    }

    /// `Reviews/<repository>/PR <number>.md`.
    pub fn path(repository: &str, number: u64) -> String {
        let repository = part(repository);
        let repository = if repository.is_empty() { "repository" } else { &repository };
        format!("Reviews/{repository}/PR {number}.md")
    }

    /// What its note first says: what it is, and each file a task to tick.
    pub fn text(&self, repository: &str, checkout: &str, at: &ZonedDateTime) -> String {
        let Self { number, url, .. } = self;
        let mut out = format!("---\npr: {number}\nurl: {url}\nrepo: {}\n", quoted(repository));
        out += &format!("checkout: {}\n", yaml_word(checkout));
        for (name, value) in [("branch", &self.head), ("base", &self.base)] {
            if let Some(value) = value {
                out += &format!("{name}: {}\n", quoted(value));
            }
        }
        out += &format!("reviewed: {}\ntags: [review]\n---\n\n", dates::moment(at, "YYYY-MM-DD"));
        out += &format!("# PR #{number}: {}\n\n[{url}]({url})\n", self.title);
        if let Some(author) = &self.author {
            let base = self.base.as_ref().map(|base| format!(" into `{base}`"));
            out += &format!("by @{author}{}\n", base.unwrap_or_default());
        }
        out += "\n## Files\n\n";
        for file in &self.files {
            out += &format!("- [ ] `{file}`\n");
        }
        if self.files.is_empty() {
            out += "(none listed)\n";
        }
        out + "\n## Notes\n\n"
    }

    /// The pull request a note is about, by its properties: its number, and
    /// the link the note was made for.
    pub fn of_note(text: &str) -> Option<(u64, Option<String>)> {
        let note = parser::parse(text);
        let number = match note.property("pr")? {
            Value::Integer(number) => u64::try_from(*number).ok()?,
            value => value.as_str()?.trim().parse().ok()?,
        };
        let url = note.property("url").and_then(Value::as_str).map(str::to_owned);
        (number > 0).then_some((number, url))
    }

    /// `owner/repository#42`, for a question to say where a comment goes;
    /// None for a link that isn't a pull request's.
    pub fn reference(link: &str) -> Option<String> {
        let (host, path) = link.trim().strip_prefix("https://")?.split_once('/')?;
        let path = path.split(['?', '#']).next()?;
        let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
        let [owner, repository, "pull", number, ..] = *parts else { return None };
        let number: u64 = number.parse().ok()?;
        (!host.is_empty() && number > 0).then(|| format!("{owner}/{repository}#{number}"))
    }

    pub fn is_same_link(one: &str, other: &str) -> bool {
        let bare = |link: &str| link.trim().trim_end_matches('/').to_lowercase();
        bare(one) == bare(other)
    }
}

/// The longest comment GitHub takes, in letters.
pub const COMMENT: usize = 65_536;

/// What a post of a note sends: all but its properties, cut to what GitHub
/// takes, which it says. None when that is nothing.
pub fn comment(text: &str) -> Option<String> {
    const CUT: &str = "\n\n… (cut: the note is longer than a comment can be)";
    let body = sections::part(text, None)?.trim();
    if body.is_empty() {
        return None;
    }
    if body.chars().nth(COMMENT).is_none() {
        return Some(body.to_owned());
    }
    let kept = body.chars().take(COMMENT - CUT.chars().count());
    Some(kept.chain(CUT.chars()).collect())
}

// An agent's

/// A note an agent asks to add: always a new file, called by its title and
/// headed with who wrote it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Addition {
    /// Without `.md`; [`Vault::free_name`](crate::vault::Vault::free_name)
    /// makes the path.
    pub name: String,
    pub body: String,
    pub author: Author,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Author {
    pub agent: Option<String>,
    pub checkout: Option<String>,
    pub branch: Option<String>,
}

impl Addition {
    /// The longest body an agent may add, in bytes.
    pub const MOST: usize = 200_000;
    /// How many of its lines the question shows, and letters of each.
    const LINES: usize = 8;
    const LINE: usize = 200;

    /// `masked` takes away what looks like a secret, before anybody sees it.
    pub fn new(title: &str, body: &str, author: Author, masked: &dyn Fn(&str) -> String) -> Self {
        Self { name: Self::name(&masked(title)), body: masked(body), author }
    }

    /// A title as a file's name: one line, that leads out of no folder, that
    /// isn't hidden and that a link can say.
    pub fn name(title: &str) -> String {
        const LONGEST: usize = 120;
        let mut line = title.replace(['\n', '\r', '\t'], " ").replace(char::is_control, "");
        for sign in ["/", ":", "\\", "*", "\"", "<", ">", "|", "?", "#", "^", "[", "]"] {
            line = line.replace(sign, "-");
        }
        let line = names::without_md(line.trim().trim_start_matches('.'));
        // A disk counts bytes, and has room for 255 of them.
        let mut cuts = (0..=LONGEST).rev().map(|letters| names::cut(line, letters));
        let cut = cuts.find(|cut| cut.len() <= 2 * LONGEST).unwrap_or_default();
        match cut.trim() {
            "" => "Note".to_owned(),
            name if name_problem(name, cfg!(windows)).is_some() => format!("Note {name}"),
            name => name.to_owned(),
        }
    }

    pub fn text(&self, at: &ZonedDateTime) -> String {
        let mut out = "---\n".to_owned();
        let Author { agent, checkout, branch } = &self.author;
        for (name, value) in [("added-by", agent), ("checkout", checkout), ("branch", branch)] {
            if let Some(value) = value {
                out += &format!("{name}: {}\n", quoted(value));
            }
        }
        let second = Timestamp::from_second(at.timestamp().as_second()).unwrap_or_default();
        out += &format!("added: {second}\n---\n{}", self.body);
        if !out.ends_with('\n') {
            out.push('\n');
        }
        out
    }

    /// What the person is asked with: where it goes, who it will say wrote
    /// it, and how it begins.
    pub fn question(&self, folder: &str) -> String {
        let place = if folder.is_empty() { "the vault's top folder" } else { folder };
        let place = if folder.is_empty() { place.to_owned() } else { format!("{place}/") };
        let Author { agent, checkout, branch } = &self.author;
        let who: Vec<&str> =
            [agent, checkout, branch].into_iter().flatten().map(|it| &**it).collect();
        let who = match &*who {
            [] => String::new(),
            who => format!("Headed with: {}\n", who.join(" · ")),
        };
        let lines: Vec<&str> = self.body.split('\n').collect();
        let shown = lines.iter().take(Self::LINES).map(|line| names::cut(line, Self::LINE));
        let mut begins = shown.collect::<Vec<_>>().join("\n").trim_end().to_owned();
        if lines.len() > Self::LINES {
            begins += &format!("\n… ({} more lines)", lines.len() - Self::LINES);
        }
        format!(
            "“{}” in {place}\n{who}\nIt begins:\n{begins}\n\nA new note: never over one that is there.",
            self.name
        )
    }
}
