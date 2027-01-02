//! A place in a checkout's code as a note names it: `src/a.rs:42`,
//! `src/a.rs:10-20`, `docs/README.md`.

use std::fmt;
use std::fs::{self, File};
use std::io::Read;
use std::ops::{Range, RangeInclusive};
use std::path::{Component, Path, PathBuf};

use crate::access;
use crate::names;

/// Lines and columns count from 1 here, as compilers and people say them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct Mention {
    /// From the checkout's folder, with `/`.
    pub path: String,
    pub line: Option<usize>,
    pub column: Option<usize>,
    /// The last line of `:10-20`.
    pub end_line: Option<usize>,
}

impl fmt::Display for Mention {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.path)?;
        let Some(line) = self.line else { return Ok(()) };
        match (self.end_line.filter(|end| *end > line), self.column) {
            (Some(end), _) => write!(f, ":{line}-{end}"),
            (None, Some(column)) => write!(f, ":{line}:{column}"),
            (None, None) => write!(f, ":{line}"),
        }
    }
}

/// Longer than any path a person writes.
const LONGEST: usize = 400;

impl Mention {
    /// A word of a note read as a mention: a file with an extension, in a
    /// folder or with a line. `notes.md` alone is prose and `e.g.` no file;
    /// an address, a path from `/` or `~` and one with `..` are none.
    pub fn parse(word: &str) -> Option<Self> {
        // What is around it, and the end of a sentence, both ways round.
        let mut word = word.trim();
        loop {
            let bare = word
                .trim_matches(|char| "`'\"()[]<>{}*".contains(char))
                .trim_end_matches(['.', ',', ';', '!', '?']);
            if bare == word {
                break;
            }
            word = bare;
        }
        let word = word.strip_prefix("./").unwrap_or(word);
        if word.len() > LONGEST {
            return None;
        }
        let mut parts = word.split(':');
        let mut mention = Self { path: parts.next()?.to_owned(), ..Self::default() };
        let number = |text: &str| text.parse().ok().filter(|number| *number > 0);
        if let Some(lines) = parts.next() {
            let (line, end) = match lines.split_once('-') {
                Some((line, end)) => (number(line)?, Some(number(end)?)),
                None => (number(lines)?, None),
            };
            if end.is_some_and(|end| end < line) {
                return None;
            }
            (mention.line, mention.end_line) = (Some(line), end);
        }
        if let Some(column) = parts.next() {
            mention.column = Some(number(column)?);
        }
        if parts.next().is_some() || (mention.column.is_some() && mention.end_line.is_some()) {
            return None;
        }
        let is_name = |part: &str| {
            !matches!(part, "" | "." | "..")
                && part.chars().all(|char| char.is_alphanumeric() || "_-.@+".contains(char))
        };
        let extension = names::name(&mention.path).rsplit_once('.');
        let has_extension = extension.is_some_and(|(stem, extension)| {
            !stem.is_empty()
                && extension.len() <= 12
                && extension.chars().all(char::is_alphanumeric)
                && extension.chars().any(char::is_alphabetic)
        });
        let is_said = mention.path.contains('/') || mention.line.is_some();
        (is_said && has_extension && mention.path.split('/').all(is_name)).then_some(mention)
    }

    /// The mention that `at` is in, in a line of a note.
    pub fn at(line: &str, at: usize) -> Option<Self> {
        Self::found_at(line, at).map(|(_, mention)| mention)
    }

    /// The same, with the word it is.
    pub(crate) fn found_at(line: &str, at: usize) -> Option<(Range<usize>, Self)> {
        let here = line.get(at..)?.chars().next()?;
        if here.is_whitespace() {
            return None;
        }
        let start = line[..at].rfind(char::is_whitespace);
        let start = start.map_or(0, |at| at + line[at..].chars().next().map_or(0, char::len_utf8));
        let end = line[at..].find(char::is_whitespace).map_or(line.len(), |end| at + end);
        let word = &line[start..end];
        // Of `[text](path)` the path.
        let mention = Self::parse(word.rsplit("](").next().unwrap_or(word))?;
        Some((start..end, mention))
    }

    /// How a note says these lines of `file`, for the editor to copy. A file
    /// out of the checkout has no mention.
    pub fn link(file: &Path, root: &Path, lines: Option<RangeInclusive<usize>>) -> Option<String> {
        let line = lines.as_ref().map(|lines| *lines.start());
        let end_line = lines.map(|lines| *lines.end()).filter(|end| Some(*end) > line);
        let path = relative(file, root)?;
        Some(format!("`{}`", Self { path, line, column: None, end_line }))
    }

    /// The file it names in the checkout at `root`, when it is there. A link
    /// that leads out of the checkout isn't followed.
    pub fn file(&self, root: &Path) -> Option<PathBuf> {
        let parts = Path::new(&self.path).components();
        if !parts.clone().all(|part| matches!(part, Component::Normal(_))) {
            return None;
        }
        let place = root.join(parts.collect::<PathBuf>());
        let is_inside = place.canonicalize().ok()?.starts_with(root.canonicalize().ok()?);
        (is_inside && place.is_file()).then_some(place)
    }
}

/// `file` from `root` down, with `/`; None for one that isn't under it.
fn relative(file: &Path, root: &Path) -> Option<String> {
    let real = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_owned());
    let (file, root) = (real(file), real(root));
    let parts: Option<Vec<&str>> =
        file.strip_prefix(root).ok()?.iter().map(|part| part.to_str()).collect();
    parts.map(|parts| parts.join("/")).filter(|path| !path.is_empty())
}

/// The checkout a note's mentions are of: its `checkout` property, when that
/// is one the app has open. A note is anyone's text, so its property never
/// opens another folder of the disk.
pub fn checkout<'a>(property: &str, home: &Path, known: &'a [PathBuf]) -> Option<&'a Path> {
    let property = property.trim();
    let path = match property.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with(['/', '\\']) => {
            home.join(rest.trim_start_matches(['/', '\\']))
        }
        _ => PathBuf::from(property),
    };
    // Two paths are the same whatever slash is at their end.
    known.iter().find(|known| path.is_absolute() && **known == path).map(|known| &**known)
}

/// A file's text to show beside a mention of it; None for anything but a
/// text file of at most `most` bytes that is on this disk.
pub fn text(file: &Path, most: u64) -> Option<String> {
    let about = fs::metadata(file).ok()?;
    // A pipe would never end.
    if !about.is_file() || about.len() > most || access::is_away(&about) {
        return None;
    }
    let mut bytes = Vec::new();
    File::open(file).ok()?.take(most + 1).read_to_end(&mut bytes).ok()?;
    String::from_utf8(bytes).ok().filter(|text| text.len() as u64 <= most)
}

/// The lines of `text` that a mention names, with `around` more on both
/// sides and their numbers, `most` of them; its first when it names none.
pub fn excerpt(text: &str, mention: &Mention, around: usize, most: usize) -> String {
    const LINE: usize = 200;
    let lines: Vec<&str> = text.split('\n').collect();
    let (first, last) = match mention.line {
        Some(line) => {
            let line = line.clamp(1, lines.len());
            let end = mention.end_line.unwrap_or(line).clamp(line, lines.len());
            (line.saturating_sub(around).max(1), end.saturating_add(around))
        }
        None => (1, lines.len()),
    };
    let last = last.min(lines.len()).min(first.saturating_add(most.max(1) - 1));
    let width = last.to_string().len();
    let said = (first..=last).map(|number| {
        let line = lines[number - 1].trim_end_matches('\r');
        let cut = names::cut(line, LINE);
        let more = if cut.len() < line.len() { "…" } else { "" };
        format!("{number:width$}  {cut}{more}")
    });
    said.collect::<Vec<_>>().join("\n")
}
