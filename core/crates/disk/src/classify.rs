//! A checkout's folders in classes: the rules by name and what is beside, then
//! Git for whether it tracks something in it and ignores it.

use std::collections::{HashMap, HashSet};
use std::ops::ControlFlow;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

use crate::git::Git;
use crate::rules::{self, Class, Facts, Names, Rule};
use crate::system::{Files, Kind, Trouble};
use crate::text;
use crate::tree::{Folder, Scan};

/// So many folders are asked of Git. The rest has no class.
const MOST: usize = 400;
/// So many folders above one are looked at for its marker.
const ABOVE: usize = 32;
/// So many above one for the checkout that it is in.
const MOST_ABOVE: usize = 64;

/// What the folders of a scan are.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Classes {
    /// Those that a rule names, and State.
    pub by_path: HashMap<PathBuf, Class>,
    /// How each that a rule named comes back.
    pub comes_back: HashMap<PathBuf, &'static str>,
    /// Those in which the last commit has something.
    pub tracked: HashSet<PathBuf>,
    /// Git answered. Without it no rule is believed.
    pub is_read: bool,
}

impl Classes {
    pub fn of(&self, folder: &Path) -> Option<Class> {
        self.by_path.get(folder).copied()
    }

    pub fn tracks(&self, folder: &Path) -> bool {
        self.tracked.contains(folder)
    }

    /// Writes them into the scan's folders.
    pub fn lay_over(&self, scan: &mut Scan) {
        for (path, class) in &self.by_path {
            if let Some(folder) = scan.folder_mut(path) {
                folder.class = Some(*class);
            }
        }
    }
}

/// `path` from `top` on, as Git writes it. `None`: not in it, or a name that
/// isn't text.
fn from_top(path: &Path, top: &Path) -> Option<String> {
    let parts: Option<Vec<&str>> =
        path.strip_prefix(top).ok()?.iter().map(std::ffi::OsStr::to_str).collect();
    Some(parts?.join("/"))
}

/// The names in a folder; none where it can't be read.
fn names_in(files: &dyn Files, folder: &Path) -> Names {
    let mut names = Names::new();
    let _ = files.reader().list(folder, true, &mut |entries| {
        names.extend(entries.iter().filter_map(|entry| entry.name.to_str()).map(str::to_owned));
        ControlFlow::Continue(())
    });
    names
}

/// Of what a rule asks for inside a folder, what is there.
fn inside(files: &dyn Files, folder: &Path) -> Names {
    let is_there = |name: &&str| files.look(&folder.join(name)).is_ok();
    rules::ASKED_INSIDE.into_iter().filter(is_there).map(str::to_owned).collect()
}

struct Candidate {
    path: PathBuf,
    from_top: String,
    rule: &'static Rule,
}

struct Looked<'a> {
    files: &'a dyn Files,
    top: &'a Path,
    names: HashMap<PathBuf, Names>,
}

impl Looked<'_> {
    fn read(&mut self, folder: &Path) {
        if !self.names.contains_key(folder) {
            self.names.insert(folder.to_owned(), names_in(self.files, folder));
        }
    }

    /// The rule for the folder at `path`, before Git is asked.
    fn rule(&mut self, path: &Path) -> Option<&'static Rule> {
        let name = path.file_name()?.to_str()?;
        let inside = inside(self.files, path);
        if !rules::is_named(name) && !inside.contains(rules::CACHE_TAG) {
            return None;
        }
        let parent = path.parent()?;
        let parent_name = parent.file_name().and_then(|name| name.to_str()).unwrap_or_default();
        let is_in_terraform = parent_name == rules::TERRAFORM_FOLDER;
        // The files that Terraform made its folder for lie beside that folder.
        let parent = if is_in_terraform { parent.parent()? } else { parent };
        let top = self.top;
        // Never above the checkout's top.
        let above: Vec<&Path> = parent
            .ancestors()
            .skip(1)
            .take_while(|folder| folder.starts_with(top))
            .take(ABOVE)
            .collect();
        self.read(parent);
        above.iter().for_each(|folder| self.read(folder));
        let above: Vec<&Names> = above.iter().map(|folder| &self.names[*folder]).collect();
        rules::rule_for(&Facts {
            name,
            beside: &self.names[parent],
            parent: parent_name,
            inside: &inside,
            above: &above,
            is_in_terraform,
        })
    }
}

/// The folders of a scan in classes. `checkout` is the top of the checkout
/// that the scan is of, or lies in.
pub fn classify(files: &dyn Files, git: &dyn Git, scan: &Scan, checkout: &Path) -> Classes {
    let mut classes = Classes::default();
    let Some(tracked) = git.folders(checkout) else { return classes };
    classes.is_read = true;
    classes.tracked = tracked.iter().map(|folder| checkout.join(folder)).collect();
    classes.tracked.insert(checkout.to_owned());
    let mut looked = Looked { files, top: checkout, names: HashMap::new() };
    let mut candidates = Vec::new();
    visit(&scan.root, &mut scan.path.clone(), &mut looked, &mut classes, &mut candidates);
    if candidates.is_empty() {
        return classes;
    }
    let names: Vec<String> = candidates.iter().map(|one| one.from_top.clone()).collect();
    let (Some(tracks), Some(ignored)) =
        (git.tracks_in(checkout, &names), git.ignores(checkout, &names))
    else {
        return classes;
    };
    for Candidate { path, from_top, rule } in candidates {
        let class = rules::decide(rule, tracks.contains(&from_top), ignored.contains(&from_top));
        classes.comes_back.insert(path.clone(), rule.comes_back);
        classes.by_path.insert(path, class);
    }
    classes
}

fn visit(
    folder: &Folder,
    path: &mut PathBuf,
    looked: &mut Looked,
    classes: &mut Classes,
    candidates: &mut Vec<Candidate>,
) {
    for child in folder.folders.iter().filter(|child| !child.is_other_volume) {
        path.push(&child.name);
        if let Some(from_top) = from_top(path, looked.top) {
            if child.name.to_str().is_some_and(rules::is_state) {
                classes.by_path.insert(path.clone(), Class::State);
                // Its providers and modules come back.
                if child.name == rules::TERRAFORM_FOLDER {
                    visit(child, path, looked, classes, candidates);
                }
            } else if let Some(rule) =
                (candidates.len() < MOST).then(|| looked.rule(path)).flatten()
            {
                candidates.push(Candidate { path: path.clone(), from_top, rule });
            } else {
                visit(child, path, looked, classes, candidates);
            }
        }
        path.pop();
    }
}

/// What one folder is now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Now {
    pub class: Class,
    /// Where a rule names it.
    pub comes_back: Option<&'static str>,
}

/// Whether the path is a place by itself: from the root on, and nowhere back.
pub(crate) fn is_plain(path: &Path) -> bool {
    path.is_absolute()
        && !path.components().any(|part| matches!(part, Component::ParentDir | Component::CurDir))
}

/// Where `path` really is, and `checkout`, one of the folders above it. Known by
/// what it is: the two may be written differently. `None`: it isn't in it.
fn found_in(files: &dyn Files, path: &Path, checkout: &Path) -> Option<(PathBuf, PathBuf)> {
    let itself = files.look_through(checkout).ok()?.identity;
    let real = files.real(path.parent()?).ok()?.join(path.file_name()?);
    let is_it = |folder: &&Path| files.look(folder).is_ok_and(|look| look.identity == itself);
    let top = real.ancestors().skip(1).take(MOST_ABOVE).find(is_it)?.to_owned();
    Some((real, top))
}

/// A folder classed again at the press, all of it read from the disk now.
///
/// # Errors
///
/// Says why it can't be classed.
pub fn class_now(
    files: &dyn Files,
    git: &dyn Git,
    path: &Path,
    checkout: &Path,
) -> Result<Now, String> {
    let found = is_plain(path).then(|| found_in(files, path, checkout)).flatten();
    let Some((path, checkout)) = &found else {
        return Err("It is not inside the checkout it was listed in.".to_owned());
    };
    let Some(from_top) = from_top(path, checkout) else {
        return Err(format!("The path of “{}” isn’t text: git can’t be asked.", text::name(path)));
    };
    const STATE: Now = Now { class: Class::State, comes_back: None };
    let parts: Vec<&str> = from_top.split('/').collect();
    let (name, folders) = parts.split_last().ok_or_else(String::new)?;
    if rules::is_state(name) {
        return Ok(STATE);
    }
    for (at, folder) in folders.iter().enumerate() {
        // What lies in `.terraform` itself goes by its rule.
        let is_parent = at + 1 == folders.len();
        if rules::is_state(folder) && !(is_parent && *folder == rules::TERRAFORM_FOLDER) {
            return Ok(STATE);
        }
    }
    if let Some(nested) = nested_repository(files, path, checkout) {
        return Err(format!(
            "It is inside “{}”, another repository: its own git decides what is in it.",
            text::name(&nested)
        ));
    }
    let mut looked = Looked { files, top: checkout, names: HashMap::new() };
    let Some(rule) = looked.rule(path) else {
        return Ok(Now { class: Class::NotRecognised, comes_back: None });
    };
    let asked = [from_top.clone()];
    let answers = (git.tracks_in(checkout, &asked), git.ignores(checkout, &asked));
    let (Some(tracks), Some(ignored)) = answers else {
        return Err(format!(
            "git couldn’t say whether it tracks anything in “{}” just now: try again.",
            text::shown(name)
        ));
    };
    let class = rules::decide(rule, !tracks.is_empty(), !ignored.is_empty());
    Ok(Now { class, comes_back: Some(rule.comes_back) })
}

/// The folder between `path` and the checkout's top, neither of them, that has
/// a `.git` of its own; the nearest.
pub fn nested_repository(files: &dyn Files, path: &Path, checkout: &Path) -> Option<PathBuf> {
    let between = path
        .ancestors()
        .skip(1)
        .take_while(|folder| *folder != checkout && folder.starts_with(checkout));
    between
        .take(MOST_ABOVE)
        .find(|folder| files.look(&folder.join(".git")).is_ok())
        .map(Path::to_owned)
}

/// The repositories inside a folder.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Inside {
    /// From the folder on, `.` for itself; the first few.
    pub found: Vec<String>,
    /// All of it was looked through. What wasn't may hold one.
    pub is_complete: bool,
}

/// Where the search for repositories stops.
#[derive(Debug, Clone, Copy)]
pub struct Bounds {
    pub entries: u64,
    pub time: Duration,
    pub found: usize,
}

impl Default for Bounds {
    fn default() -> Self {
        Self { entries: 2_000_000, time: Duration::from_secs(5), found: 3 }
    }
}

/// Looks for a `.git` in and under `folder`: a repository's folder, or the file
/// of a worktree or a submodule.
pub fn repositories_inside(files: &dyn Files, folder: &Path, bounds: Bounds) -> Inside {
    let start = Instant::now();
    let reader = files.reader();
    let mut inside = Inside { found: Vec::new(), is_complete: true };
    let mut waiting = vec![folder.to_owned()];
    let mut entries = 0;
    while let Some(path) = waiting.pop() {
        let mut holds = false;
        let listed = reader.list(&path, false, &mut |some| {
            entries += some.len() as u64;
            if entries > bounds.entries || start.elapsed() >= bounds.time {
                inside.is_complete = false;
                return ControlFlow::Break(());
            }
            for entry in some {
                // A disk that takes `.GIT` for `.git` has it as Git's.
                if entry.name.eq_ignore_ascii_case(".git") {
                    holds = true;
                } else if entry.look.kind == Kind::Folder {
                    if entry.is_mount || entry.look.is_in_the_cloud {
                        inside.is_complete = false;
                    } else {
                        waiting.push(path.join(&entry.name));
                    }
                }
            }
            ControlFlow::Continue(())
        });
        if holds {
            let from = text::inside(&path, folder);
            inside.found.push(if from.is_empty() { ".".to_owned() } else { from });
            if inside.found.len() >= bounds.found {
                return inside;
            }
        }
        match listed {
            Ok(0) => {}
            Err(Trouble::Gone) if path != folder => {}
            Ok(_) | Err(_) => inside.is_complete = false,
        }
        if entries > bounds.entries || start.elapsed() >= bounds.time {
            break;
        }
    }
    inside
}

#[cfg(test)]
mod tests;
