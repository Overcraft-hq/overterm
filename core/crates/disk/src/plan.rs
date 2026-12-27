//! Several caches cleaned at once: one question that says of each what happens
//! to it. The commands are typed into one new tab and wait for the person's
//! Return, the folders go to the trash, Docker's are left to its page, and the
//! rest is named with why nothing happens. None is asked about in weaker words
//! than alone.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::caches::{Clean, Row, State};
use crate::question::{Left, Question, TYPE, left_out, move_button};
use crate::system::Os;
use crate::text;

/// A command that is typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Typed {
    pub id: String,
    pub name: String,
    pub line: String,
    pub is_dry_run: bool,
    /// `None`: not known, or a dry run.
    pub frees: Option<u64>,
    pub takes_all: bool,
    pub note: String,
}

/// A cache whose folders go to the trash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Moved {
    pub id: String,
    pub name: String,
    pub paths: Vec<PathBuf>,
    /// `None`: not all of it was read.
    pub size: Option<u64>,
    pub note: String,
}

/// One that nothing is done about here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Passed {
    pub id: String,
    pub name: String,
    pub why: String,
    pub size: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Plan {
    pub typed: Vec<Typed>,
    pub moved: Vec<Moved>,
    pub docker: Vec<Passed>,
    pub skipped: Vec<Passed>,
}

impl Plan {
    /// `rows` in the list's order. `busy`: by a row's id, why its feature
    /// doesn't let it go now.
    pub fn new(rows: &[&Row], busy: &HashMap<String, String>) -> Self {
        let mut plan = Self::default();
        for row in rows {
            let (id, name) = (row.cache.id.clone(), row.cache.name.clone());
            let note = row.cache.note.clone();
            let size = row.size.filter(|_| row.state == State::Measured);
            let passed = |why: &str, size| Passed {
                id: id.clone(),
                name: name.clone(),
                why: why.to_owned(),
                size,
            };
            match (&row.cache.clean, &row.state) {
                (Clean::Nothing(why), _) => plan.skipped.push(passed(why, size)),
                (Clean::Look(_), _) => {
                    plan.skipped.push(passed("not read yet — Look in Downloads first", None));
                }
                (Clean::Docker, _) => {
                    plan.docker.push(passed("Clean Up on the Docker page", size));
                }
                (_, State::Measuring) => plan.skipped.push(passed("still measuring", None)),
                (_, State::Unreadable(why)) => plan.skipped.push(passed(why, None)),
                (Clean::Command { .. }, _) => {
                    let Some((line, is_dry_run)) = row.next_command() else { continue };
                    let frees = row.could_go().filter(|_| !is_dry_run);
                    let (line, takes_all) = (line.to_owned(), row.cache.takes_all);
                    plan.typed.push(Typed { id, name, line, is_dry_run, frees, takes_all, note });
                }
                (Clean::Trash(paths), _) => match busy.get(&id) {
                    Some(why) => plan.skipped.push(passed(why, size)),
                    None => {
                        let (paths, size) = (paths.clone(), size.filter(|_| row.is_whole()));
                        plan.moved.push(Moved { id, name, paths, size, note });
                    }
                },
            }
        }
        plan
    }

    pub fn count(&self) -> usize {
        self.typed.len() + self.moved.len() + self.docker.len() + self.skipped.len()
    }

    /// Something happens.
    pub fn acts(&self) -> bool {
        !self.typed.is_empty() || !self.moved.is_empty()
    }

    /// The one line that is typed. Each command runs whether the one before it
    /// failed or not.
    pub fn line(&self) -> Option<String> {
        let lines: Vec<&str> = self.typed.iter().map(|one| &*one.line).collect();
        (!lines.is_empty()).then(|| lines.join("; "))
    }

    /// `up to 4.2 GB`, `at least 4.2 GB`; `None`: nothing that is known.
    pub fn total(&self) -> Option<String> {
        let runs = || self.typed.iter().filter(|one| !one.is_dry_run);
        let total: u64 = runs().filter_map(|one| one.frees).sum::<u64>()
            + self.moved.iter().filter_map(|one| one.size).sum::<u64>();
        if total == 0 {
            return None;
        }
        let is_unknown = runs().any(|one| one.frees.is_none())
            || self.moved.iter().any(|one| one.size.is_none());
        let words = if runs().any(|one| !one.takes_all) {
            "up to "
        } else if is_unknown {
            "at least "
        } else {
            ""
        };
        Some(format!("{words}{}", text::size(total)))
    }

    /// `Clean Selected (3) — up to 4.2 GB…`.
    pub fn menu(&self) -> String {
        let total = self.total().map(|total| format!(" — {total}")).unwrap_or_default();
        format!("Clean Selected ({}){total}…", self.count())
    }

    /// Why the menu's item is greyed.
    pub fn unavailable(&self) -> Option<String> {
        if self.acts() {
            return None;
        }
        Some(match (&self.docker[..], &self.skipped[..]) {
            ([_, ..], []) => {
                "Docker’s are cleaned on the Docker page: Clean Up on the Docker Page…".to_owned()
            }
            ([], [only]) => format!("Nothing to clean: {} — {}", only.name, only.why),
            (docker, _) => {
                let docker = if docker.is_empty() {
                    ""
                } else {
                    "Docker’s are cleaned on the Docker page; "
                };
                format!("Nothing to clean here: {docker}the rest have nothing Overterm cleans")
            }
        })
    }

    /// Every folder that is to go to the trash.
    pub fn paths(&self) -> Vec<PathBuf> {
        self.moved.iter().flat_map(|one| one.paths.iter().cloned()).collect()
    }

    /// Without what a look just before refused.
    #[must_use]
    pub fn without(mut self, left: &[Left]) -> Self {
        let why: HashMap<&Path, &str> = left.iter().map(|one| (&*one.path, &*one.why)).collect();
        for mut one in std::mem::take(&mut self.moved) {
            let count = one.paths.len();
            let first = one.paths.iter().find_map(|path| why.get(&**path)).copied();
            one.paths.retain(|path| !why.contains_key(&**path));
            if let (Some(why), true) = (first, one.paths.is_empty()) {
                let Moved { id, name, size, .. } = one;
                self.skipped.push(Passed { id, name, why: why.to_owned(), size });
                continue;
            }
            if one.paths.len() < count {
                one.size = None;
            }
            self.moved.push(one);
        }
        self
    }

    /// The question, with what a look just before left out.
    pub fn question(&self, left: &[Left], (os, home): (Os, &Path)) -> Question {
        let button = match (self.typed.is_empty(), self.moved.is_empty()) {
            (false, false) => format!("Type and {}", move_button(os)),
            (false, true) => TYPE.to_owned(),
            (true, _) => move_button(os),
        };
        let mut parts: Vec<String> =
            [self.typed_part(), self.moved_part(os, home), self.docker_part(), self.skipped_part()]
                .into_iter()
                .flatten()
                .collect();
        parts.push(self.total().map_or_else(
            || "Nothing measured could go. Nothing is deleted here.".to_owned(),
            |total| format!("Together {total} could go. Nothing is deleted here."),
        ));
        if !left.is_empty() {
            parts.push(format!("Left out, read just now:\n{}", left_out(left, home).join("\n")));
        }
        let what = if self.count() == 1 { "tool" } else { "tools" };
        Question {
            title: format!("Clean {} selected {what}?", self.count()),
            scope: "~".to_owned(),
            detail: parts.join("\n\n"),
            button,
            typed: None,
        }
    }

    fn typed_part(&self) -> Option<String> {
        let line = self.line()?;
        let mut words = format!(
            "Typed into one new tab in your home folder, not run — press Return there to run them \
             one after another, as shown; each runs whether the one before it failed or not, its \
             own output under it:\n\n{line}\n"
        );
        for one in &self.typed {
            words.push_str(&format!("\n• {}", one.name));
            if one.is_dry_run {
                words.push_str(
                    " — its dry run: lists what would go, removes nothing; Clean again types the \
                     command itself",
                );
                continue;
            }
            if let Some(frees) = one.frees {
                let up_to = if one.takes_all { "" } else { "up to " };
                words.push_str(&format!(" — {up_to}{}", text::size(frees)));
            }
            if !one.note.is_empty() {
                words.push_str(&format!(" — then: {}", one.note));
            }
        }
        Some(words)
    }

    fn moved_part(&self, os: Os, home: &Path) -> Option<String> {
        const NAMED: usize = 5;
        let mut words = format!(
            "Moved to the {} — the space comes back once it is emptied, and they can be put back \
             until then:",
            os.trash()
        );
        for one in &self.moved {
            let size = one.size.map_or_else(|| "size not all read".to_owned(), text::size);
            words.push_str(&format!("\n• {} — {size}", one.name));
            for path in one.paths.iter().take(NAMED) {
                words.push_str(&format!("\n    {}", text::path(path, home)));
            }
            if one.paths.len() > NAMED {
                words.push_str(&format!("\n    …and {} more", one.paths.len() - NAMED));
            }
            if !one.note.is_empty() {
                words.push_str(&format!("\n    then: {}", one.note));
            }
        }
        (!self.moved.is_empty()).then_some(words)
    }

    fn docker_part(&self) -> Option<String> {
        let mut words =
            "Not cleaned here — Docker’s go through Clean Up on the Docker page, which \
                         lists what goes and names the engine first:"
                .to_owned();
        for one in &self.docker {
            let size = one.size.map(|size| format!(" — {}", text::size(size))).unwrap_or_default();
            words.push_str(&format!("\n• {}{size}", one.name));
        }
        (!self.docker.is_empty()).then_some(words)
    }

    fn skipped_part(&self) -> Option<String> {
        let lines: Vec<String> =
            self.skipped.iter().map(|one| format!("\n• {} — {}", one.name, one.why)).collect();
        (!lines.is_empty()).then(|| format!("Skipped — nothing to clean:{}", lines.concat()))
    }

    /// What is said once they are typed.
    pub fn typed_said(&self) -> Option<String> {
        let dry = self.typed.iter().filter(|one| one.is_dry_run).count();
        let dry = match dry {
            0 => String::new(),
            1 => " One is a dry run: Clean again types the command itself.".to_owned(),
            dry => format!(" {dry} are dry runs: Clean again types the command itself."),
        };
        let count = text::count(self.typed.len() as u64, "command", "commands");
        (!self.typed.is_empty()).then(|| {
            format!(
                "{count} typed in a new tab, not run — press Return there, then Measure Again.{dry}"
            )
        })
    }
}

/// The commands themselves, never their dry runs, a line each: for the
/// clipboard.
pub fn commands(rows: &[&Row]) -> Option<String> {
    let line = |row: &&Row| match &row.cache.clean {
        Clean::Command { line, .. } => Some(line.clone()),
        _ => None,
    };
    let lines: Vec<String> = rows.iter().filter_map(line).collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

#[cfg(test)]
mod tests;
