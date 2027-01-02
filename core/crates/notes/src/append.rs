//! What is put into a note from elsewhere: a line typed from anywhere, what a
//! terminal printed, a picture. [`Vault::edit`](crate::vault::Vault::edit)
//! writes it, [`Vault::ensure`](crate::vault::Vault::ensure) makes the note.
//!
//! Where something was typed is given as it is shown, `~/code/app`: what the
//! home folder is, the caller knows.

use jiff::ZonedDateTime;

use crate::dates;
use crate::links::Resolver;
use crate::names;
use crate::obsidian::{LinkFormat, Settings};
use crate::rename;
use crate::vault::{Problem, Vault};

/// `entry` after `note`, a blank line between, with the note's line endings.
pub fn after(note: &str, entry: &str) -> String {
    let ending = ending(note);
    let between = match note {
        "" => 0,
        _ => 2 - note.rsplit(ending).take(2).take_while(|line| line.is_empty()).count(),
    };
    format!("{note}{}{}", ending.repeat(between), entry.replace('\n', ending))
}

pub(crate) fn ending(note: &str) -> &'static str {
    if note.contains("\r\n") { "\r\n" } else { "\n" }
}

/// What a terminal printed, as it printed it, under the time and the command
/// it came from.
pub fn terminal(
    text: &str,
    command: Option<&str>,
    folder: Option<&str>,
    at: &ZonedDateTime,
    settings: &Settings,
) -> String {
    let mut heading = format!("#### {}", dates::moment(at, &settings.template_time_format));
    if let Some(command) = command.and_then(one_line) {
        heading += &format!(" — `{}`", command.replace('`', "'"));
    }
    if let Some(folder) = folder.filter(|folder| !folder.is_empty()) {
        heading += &format!(" in {folder}");
    }
    let fence = fence(text);
    format!("{heading}\n{fence}\n{}\n{fence}\n", text.trim_matches(['\n', '\r']))
}

/// Longer than any run of backticks in `text`.
fn fence(text: &str) -> String {
    let runs = text.split(|char| char != '`').map(str::len);
    "`".repeat(runs.max().unwrap_or(0).saturating_add(1).max(3))
}

fn one_line(text: &str) -> Option<String> {
    let lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
    Some(lines.collect::<Vec<_>>().join(" ")).filter(|line| !line.is_empty())
}

/// A typed line as a list item or a task; None when nothing was typed.
pub fn item(typed: &str, is_task: bool) -> Option<String> {
    Some(format!("{}{}", if is_task { "- [ ] " } else { "- " }, one_line(typed)?))
}

/// What a quick line goes under: the time, and where it was typed. A branch's
/// note says its checkout itself, so there it is the time alone.
pub fn heading(
    at: &ZonedDateTime,
    settings: &Settings,
    checkout: Option<&str>,
    branch: Option<&str>,
) -> String {
    let time = dates::moment(at, &settings.template_time_format);
    let branch = branch.filter(|branch| !branch.is_empty());
    match (checkout.filter(|checkout| !checkout.is_empty()), branch) {
        (None, _) => format!("#### {time}"),
        (Some(checkout), None) => format!("#### {time} — {checkout}"),
        (Some(checkout), Some(branch)) => format!("#### {time} — {checkout} ({branch})"),
    }
}

/// `item` at the end of `note`: under its last heading when that is `heading`
/// and nothing but items follow it, else under a new one.
pub fn under(note: &str, heading: &str, item: &str) -> String {
    let kept = note.trim_end();
    let mut above = kept.lines().rev().skip_while(|line| line.starts_with("- "));
    if above.next() == Some(heading) {
        let ending = ending(note);
        return format!("{kept}{ending}{item}{ending}");
    }
    after(note, &format!("{heading}\n{item}\n"))
}

/// Obsidian's name for a pasted picture.
pub fn pasted_name(at: &ZonedDateTime, extension: &str) -> String {
    format!("Pasted image {}.{extension}", dates::moment(at, "YYYYMMDDHHmmss"))
}

/// What shows the file at `path` in the note at `source`: `![[name]]`, or
/// `![](path)` where the vault has Markdown links.
pub fn embed(path: &str, source: &str, resolver: &Resolver, settings: &Settings) -> String {
    let format = settings.link_format;
    if !settings.markdown_links {
        return format!("![[{}]]", resolver.link_text(path, source, format));
    }
    let folder = names::folder(source);
    let target = match format {
        LinkFormat::Relative => names::relative(path, folder),
        LinkFormat::Shortest | LinkFormat::Absolute => path.to_owned(),
    };
    format!("![]({})", rename::escaped(&target))
}

/// A file pasted into a note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attached {
    /// Its name, without the extension.
    pub name: String,
    pub extension: String,
    pub contents: Vec<u8>,
}

/// Keeps what was pasted into the note at `source` where the vault has its
/// attachments, each under a name that is free there, and gives what shows them in the
/// note, a line each. On a failure what was kept before it stays.
pub fn attach(
    vault: &Vault,
    source: &str,
    files: &[Attached],
    resolver: &Resolver,
) -> Result<String, Problem> {
    let folder = vault.folder_for_attachment(source);
    let mut resolver = resolver.clone();
    let mut paths = Vec::new();
    for Attached { name, extension, contents } in files {
        let path = vault.free_name(name, extension, &folder);
        vault.add(&path, contents)?;
        resolver.add(path.as_str().into());
        paths.push(path);
    }
    // All of them are known by now, so each has the shortest name that means it.
    let shown = paths.iter().map(|path| embed(path, source, &resolver, vault.settings()));
    Ok(shown.collect::<Vec<_>>().join("\n"))
}
