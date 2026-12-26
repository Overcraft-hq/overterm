//! What a new note starts with: Obsidian's Templates, its Daily notes, and
//! the notes made for a link nobody has written yet.

use jiff::ZonedDateTime;
use jiff::civil::Date;

use crate::dates;
use crate::names::{self, Order};
use crate::obsidian::Settings;
use crate::vault::{Made, Problem, Vault, name_problem, title};

/// `text` with its `{{title}}`, `{{date}}` and `{{time}}` filled in, in the
/// vault's formats or in one given after a colon: `{{date:dddd, MMMM Do}}`.
pub fn apply(text: &str, title: &str, at: &ZonedDateTime, settings: &Settings) -> String {
    fill(text, |name, format| match name {
        "title" => Some(title.to_owned()),
        "date" => Some(dates::moment(at, format.unwrap_or(&settings.template_date_format))),
        "time" => Some(dates::moment(at, format.unwrap_or(&settings.template_time_format))),
        _ => None,
    })
}

/// `text` with every `{{name}}` and `{{name:format}}` that `said` knows said;
/// the others are left. Names are asked for in lower case.
pub(crate) fn fill(text: &str, said: impl Fn(&str, Option<&str>) -> Option<String>) -> String {
    let mut out = String::with_capacity(text.len());
    // Up to where `text` is in `out`, and from where the next is looked for.
    let (mut done, mut from) = (0, 0);
    while let Some(close) = text[from..].find("}}").map(|at| from + at) {
        if let Some(open) = text[from..close].rfind("{{").map(|at| from + at) {
            let (name, format) = match text[open + 2..close].split_once(':') {
                Some((name, format)) => (name, Some(format.trim())),
                None => (&text[open + 2..close], None),
            };
            if let Some(said) = said(&name.trim().to_lowercase(), format) {
                out.push_str(&text[done..open]);
                out.push_str(&said);
                done = close + 2;
            }
        }
        from = close + 2;
    }
    out + &text[done..]
}

/// The notes of the templates folder, for the person to pick from.
pub fn templates<'a>(notes: impl Iterator<Item = &'a str>, settings: &Settings) -> Vec<&'a str> {
    let folder = names::key(bare(&settings.templates_folder));
    let mut templates: Vec<&str> = notes
        .filter(|path| !folder.is_empty() && names::key(names::folder(path)) == folder)
        .collect();
    templates.sort_by_cached_key(|path| Order::of(names::name(path)));
    templates
}

/// The path of a day's note; the format may hold folders.
pub fn daily_note(at: &ZonedDateTime, settings: &Settings) -> String {
    let name = dates::moment(at, &settings.daily_format);
    match bare(&settings.daily_folder) {
        "" => format!("{name}.md"),
        folder => format!("{folder}/{name}.md"),
    }
}

/// The day `path` is the daily note of: its name is the one the format gives
/// that day, letter for letter.
pub fn day_of(path: &str, settings: &Settings) -> Option<Date> {
    let name = names::without(path, ".md")?;
    let name = match bare(&settings.daily_folder) {
        "" => name,
        folder => {
            let depth = folder.split('/').count();
            let (at, _) = name.match_indices('/').nth(depth - 1)?;
            (names::key(&name[..at]) == names::key(folder)).then(|| &name[at + 1..])?
        }
    };
    dates::day(name, &settings.daily_format)
}

/// Every daily note of `notes` with its day, the oldest first.
pub fn daily_notes<'a>(
    notes: impl Iterator<Item = &'a str>,
    settings: &Settings,
) -> Vec<(Date, &'a str)> {
    let mut days: Vec<_> = notes.filter_map(|path| Some((day_of(path, settings)?, path))).collect();
    days.sort();
    days
}

/// The daily note next before `day`, or next after it.
pub fn beside<'a>(day: Date, is_after: bool, notes: &[(Date, &'a str)]) -> Option<&'a str> {
    let at = if is_after {
        notes.partition_point(|(it, _)| *it <= day)
    } else {
        notes.partition_point(|(it, _)| *it < day).checked_sub(1)?
    };
    notes.get(at).map(|(_, path)| *path)
}

/// A folder as people write one in a setting: `/Daily/`.
fn bare(folder: &str) -> &str {
    folder.trim_matches(['/', ' '])
}

impl Vault {
    /// The path of a template as a setting names it, with `.md` or without;
    /// None for no name, and for one out of the vault.
    pub fn template(&self, name: &str) -> Option<String> {
        let name = names::standardized(bare(name)).filter(|name| !name.is_empty())?;
        Some(format!("{}.md", names::without_md(&name)))
    }

    /// The note of the day `at`, made from the vault's daily template when
    /// there is none yet. A template that isn't there is an empty one.
    pub fn daily_note(&self, at: &ZonedDateTime) -> Result<Made, Problem> {
        let settings = self.settings();
        let path = daily_note(at, settings);
        self.ensure(&path, || {
            let Some(template) = self.template(&settings.daily_template) else {
                return Ok(String::new());
            };
            match self.read(&template) {
                Ok(text) => Ok(apply(&text, title(&path), at, settings)),
                Err(problem) if problem.is_not_found() => Ok(String::new()),
                Err(problem) => Err(problem),
            }
        })
    }

    /// The note a link at `source` names that nobody has written yet, made
    /// where the link then finds it: beside the new notes, or where its own
    /// folders say.
    pub fn linked_note(&self, target: &str, source: &str) -> Result<Made, Problem> {
        let outside = || Problem::Outside(target.to_owned());
        let name = target.trim();
        if name.is_empty() {
            return Err(Problem::Name(name_problem(name, false).unwrap_or_default()));
        }
        let folder = match name.split('/').next() {
            Some("." | "..") => names::folder(source).to_owned(),
            _ if name.contains('/') => String::new(),
            _ => self.folder_for_new_note(Some(source)),
        };
        let path = names::standardized(&format!("{folder}/{name}")).ok_or_else(outside)?;
        let path = format!("{}.md", names::without_md(&path));
        self.ensure(&path, || {
            let mut names = names::without_md(&path).split('/');
            match names.find_map(|name| name_problem(name, cfg!(windows))) {
                Some(problem) => Err(Problem::Name(problem)),
                None => Ok(String::new()),
            }
        })
    }

    /// A new note called `name`, from a template when one is given. A
    /// template that can't be read makes no note.
    pub fn make_note(
        &self,
        name: &str,
        folder: &str,
        template: Option<&str>,
        at: &ZonedDateTime,
    ) -> Result<String, Problem> {
        let path = self.new_note(name, folder)?;
        let text = match template {
            Some(template) => apply(&self.read(template)?, title(&path), at, self.settings()),
            None => String::new(),
        };
        self.add(&path, text.as_bytes())?;
        Ok(path)
    }
}
