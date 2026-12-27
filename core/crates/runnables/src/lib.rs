//! What a checkout has to run, by its own files: the targets of a Makefile, the scripts
//! of `package.json`, the recipes of a justfile (Swift's `RepoTasks`).
//!
//! They are read from the text alone. Nothing is run to list them, no `make -p` and no
//! `just --list`: a Makefile that is only read runs what is in it, by `$(shell …)`. What
//! one includes isn't followed.
//!
//! Whoever wrote the repository chose the names, and a name becomes part of a line that
//! is typed into a terminal: see [`Runnable::line`].

mod just;
mod make;
mod scripts;

use std::fs::File;
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};

use overterm_command_line::quote::{has_control, is_control, quoted};

/// No such file is larger, but for one that a program wrote.
const LARGEST: u64 = 512 * 1024;
/// More folders than any file is deep.
const DEEPEST: usize = 64;
/// Of what is said beside a name.
const LONGEST: usize = 120;

/// The first of these that is there, as GNU make looks for them.
const MAKEFILES: [&str; 3] = ["GNUmakefile", "makefile", "Makefile"];
const JUSTFILES: [&str; 4] = ["justfile", "Justfile", ".justfile", "JUSTFILE"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Make,
    Npm,
    Pnpm,
    Yarn,
    Bun,
    Just,
}

impl Tool {
    fn runs(self) -> &'static str {
        match self {
            Self::Make => "make",
            Self::Npm => "npm run",
            Self::Pnpm => "pnpm run",
            Self::Yarn => "yarn run",
            Self::Bun => "bun run",
            Self::Just => "just",
        }
    }

    /// The file it reads, as it is called most.
    fn file(self) -> &'static str {
        match self {
            Self::Make => "Makefile",
            Self::Npm | Self::Pnpm | Self::Yarn | Self::Bun => "package.json",
            Self::Just => "justfile",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Runnable {
    pub tool: Tool,
    pub name: String,
    /// In one line: a script's own, a recipe's parameters, what is written beside a
    /// target.
    pub detail: Option<String>,
}

impl Runnable {
    /// None for a name that can't be typed: one that a terminal or a shell would act on,
    /// or that its program would take for an option.
    fn new(tool: Tool, name: &str, detail: &str) -> Option<Self> {
        let can_be_typed = !name.is_empty() && !name.starts_with('-') && !has_control(name);
        let detail = in_a_line(detail);
        let detail = (!detail.is_empty()).then_some(detail);
        can_be_typed.then(|| Self { tool, name: name.to_owned(), detail })
    }

    /// What starts it, in the folder of its file. It holds no Return and nothing else
    /// that a terminal acts on.
    pub fn line(&self) -> String {
        format!("{} {}", self.tool.runs(), quoted(&self.name))
    }
}

fn in_a_line(text: &str) -> String {
    let clean: String = text.chars().map(|c| if is_control(c) { ' ' } else { c }).collect();
    let words: Vec<&str> = clean.split_whitespace().collect();
    let line = words.join(" ");
    match line.char_indices().nth(LONGEST) {
        Some((at, _)) => format!("{}…", &line[..at]),
        None => line,
    }
}

/// What one file has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// Where its runnables are started.
    pub folder: PathBuf,
    /// From the checkout's top: `packages/web/package.json`.
    pub file: String,
    pub runnables: Vec<Runnable>,
}

/// Those for `file`: of its folder and of each one above it, the nearest first, as far
/// as `top`, its checkout. It blocks.
pub fn of(file: &Path, top: &Path) -> Vec<Found> {
    let Some(folder) = file.parent() else { return Vec::new() };
    let is_inside = folder.starts_with(top);
    let above = folder.ancestors().take(if is_inside { DEEPEST } else { 1 });
    let folders: Vec<&Path> = above.take_while(|it| !is_inside || it.starts_with(top)).collect();
    let mut found = Vec::new();
    for (at, folder) in folders.iter().enumerate() {
        let below = folder.strip_prefix(top).unwrap_or(Path::new(""));
        let mut add = |tool: Tool, runnables: Vec<Runnable>| {
            if !runnables.is_empty() {
                let file = below.join(tool.file()).display().to_string();
                found.push(Found { folder: (*folder).to_owned(), file, runnables });
            }
        };
        if let Some(text) = first(folder, &MAKEFILES) {
            add(Tool::Make, make::targets(&text));
        }
        if let Some(text) = read(&folder.join("package.json")) {
            let tool = scripts::runner(&folders[at..], |it| read(&it.join("package.json")));
            add(tool, scripts::scripts(&text, tool));
        }
        if let Some(text) = first(folder, &JUSTFILES) {
            add(Tool::Just, just::recipes(&text));
        }
    }
    found
}

fn first(folder: &Path, names: &[&str]) -> Option<String> {
    names.iter().find_map(|name| read(&folder.join(name)))
}

fn read(file: &Path) -> Option<String> {
    let bytes = bytes_of(file).ok()??;
    let text = String::from_utf8_lossy(&bytes);
    Some(text.strip_prefix('\u{feff}').unwrap_or(&text).to_owned())
}

/// Of a file that is one itself: a link may lead out of the checkout.
fn bytes_of(path: &Path) -> io::Result<Option<Vec<u8>>> {
    let mut options = File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use rustix::fs::OFlags;
        // Not held up by a pipe of that name.
        let flags = (OFlags::NOFOLLOW | OFlags::NONBLOCK).bits();
        std::os::unix::fs::OpenOptionsExt::custom_flags(&mut options, flags as i32);
    }
    #[cfg(not(unix))]
    if std::fs::symlink_metadata(path)?.is_symlink() {
        return Ok(None);
    }
    let file = options.open(path)?;
    let about = file.metadata()?;
    if !about.is_file() || about.len() > LARGEST {
        return Ok(None);
    }
    let mut bytes = Vec::new();
    file.take(LARGEST).read_to_end(&mut bytes)?;
    Ok(Some(bytes))
}

#[cfg(test)]
mod tests;
