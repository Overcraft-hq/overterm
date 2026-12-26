//! What Overterm wrote into notes that no editor had open — a task ticked in
//! a list, a line added to today's note, the links a rename wrote again —
//! kept for a while, so that the last of it can be put back.
//!
//! Kept are each note's text from before and a hash of what was written, in
//! Overterm's own folder and never in the vault. What is typed in an editor
//! is the editor's to undo.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use jiff::{SignedDuration, Timestamp};
use serde_json::{Value as Json, json};
use sha2::{Digest, Sha256};

use crate::names;
use crate::rename::Rewritten;
use crate::vault::{Problem, Vault, title};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Written {
    /// Of the vault, where the note is now.
    pub path: String,
    pub before: String,
    /// SHA-256 of what was written: a note that says something else by now
    /// isn't put back.
    after: String,
}

impl Written {
    pub fn new(path: &str, before: &str, after: &str) -> Self {
        Self { path: path.to_owned(), before: before.to_owned(), after: hash(after) }
    }
}

impl From<&Rewritten> for Written {
    fn from(it: &Rewritten) -> Self {
        Self::new(&it.path, &it.before, &it.after)
    }
}

/// One thing Overterm did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Done {
    /// `Ticked a task in “Plan”`
    pub label: String,
    /// The vault's folder. What is put back goes into that one, whichever is
    /// open by now.
    pub root: PathBuf,
    pub at: Timestamp,
    pub written: Vec<Written>,
    /// A note or a folder that was moved: from where, to where.
    pub moved: Option<(String, String)>,
    /// The file it is kept in.
    file: Option<String>,
}

impl Done {
    pub fn new(label: &str, vault: &Vault, at: Timestamp, written: Vec<Written>) -> Self {
        let (label, root) = (label.to_owned(), vault.root().to_owned());
        Self { label, root, at, written, moved: None, file: None }
    }

    /// Together with a move of `from` to `to`.
    pub fn moving(self, from: &str, to: &str) -> Self {
        Self { moved: Some((from.to_owned(), to.to_owned())), ..self }
    }

    /// Why it can't be put back now: a note that changed since or isn't there
    /// any more, or the old place of what was moved taken.
    pub fn refusal(&self, vault: &Vault) -> Option<String> {
        for it in &self.written {
            let name = title(&it.path);
            match vault.read(&it.path) {
                Ok(now) if hash(&now) == it.after => {}
                Ok(_) => {
                    return Some(format!(
                        "“{name}” changed after Overterm wrote it: putting it back would lose that."
                    ));
                }
                Err(problem) if problem.is_not_found() => {
                    return Some(format!("“{name}” isn't there any more."));
                }
                Err(problem) => return Some(problem.to_string()),
            }
        }
        let (from, to) = self.moved.as_ref()?;
        if !vault.exists(to) {
            return Some(format!("“{}” isn't where Overterm moved it any more.", title(to)));
        }
        (vault.exists(from) && !vault.is_same_file(from, to))
            .then(|| format!("Something is at the old place of “{}” now.", title(from)))
    }

    /// Where a note is once the move is undone.
    fn place_before(&self, path: &str) -> String {
        match &self.moved {
            Some((from, to)) if names::is_within(path, to) => {
                format!("{from}{}", &path[to.len()..])
            }
            _ => path.to_owned(),
        }
    }

    /// What is asked before it is put back: what it was, when, which notes.
    pub fn question(&self, now: Timestamp) -> String {
        const NAMED: usize = 8;
        let mut lines = vec![format!("{}, {}.", self.label, age(now.duration_since(self.at)))];
        if let Some((from, _)) = &self.moved {
            lines.push(format!("Moved back to {}.", names::name(from)));
        }
        let mut names: Vec<&str> = self.written.iter().map(|it| title(&it.path)).collect();
        let more = names.len().saturating_sub(NAMED);
        names.truncate(NAMED);
        let more = if more > 0 { format!(" and {more} more") } else { String::new() };
        let said = names.join(", ") + &more;
        match self.written.len() {
            0 => {}
            1 => lines.push(format!("Its note goes back to what it said before: {said}.")),
            _ => lines.push(format!("These notes go back to what they said before: {said}.")),
        }
        lines.join("\n")
    }

    /// Puts it back. When it stops on the way, this is what is left to put
    /// back, where that is by now.
    fn put_back(&mut self, vault: &Vault) -> Result<(), Problem> {
        if let Some((from, to)) = &self.moved {
            vault.rename(to, from)?;
            let places = self.written.iter().map(|it| self.place_before(&it.path));
            let places: Vec<String> = places.collect();
            self.written.iter_mut().zip(places).for_each(|(it, place)| it.path = place);
            self.moved = None;
        }
        while let Some(it) = self.written.first() {
            let changed = || Problem::Changed(title(&it.path).to_owned());
            vault.edit(&it.path, |now| {
                if hash(now) == it.after { Ok(it.before.clone()) } else { Err(changed()) }
            })??;
            self.written.remove(0);
        }
        Ok(())
    }

    fn json(&self) -> Json {
        let written = self
            .written
            .iter()
            .map(|it| json!({"path": it.path, "before": it.before, "after": it.after}));
        json!({
            "label": self.label,
            "root": self.root.to_str(),
            "at": self.at.as_millisecond(),
            "written": written.collect::<Vec<_>>(),
            "moved": self.moved,
        })
    }

    fn of_json(json: &Json, file: &str) -> Option<Self> {
        let text = |json: &Json| json.as_str().map(str::to_owned);
        let written = json["written"].as_array()?.iter().map(|it| {
            let (path, before) = (text(&it["path"])?, text(&it["before"])?);
            Some(Written { path, before, after: text(&it["after"])? })
        });
        let moved = &json["moved"];
        Some(Self {
            label: text(&json["label"])?,
            root: text(&json["root"])?.into(),
            at: Timestamp::from_millisecond(json["at"].as_i64()?).ok()?,
            written: written.collect::<Option<_>>()?,
            moved: if moved.is_null() { None } else { Some((text(&moved[0])?, text(&moved[1])?)) },
            file: Some(file.to_owned()),
        })
    }
}

fn hash(text: &str) -> String {
    Sha256::digest(text).iter().map(|byte| format!("{byte:02x}")).collect()
}

fn age(age: SignedDuration) -> String {
    match age.as_secs() {
        ..60 => "just now".to_owned(),
        seconds @ ..3_600 => format!("{} min ago", seconds / 60),
        seconds @ ..86_400 => format!("{} h ago", seconds / 3_600),
        seconds => format!("{} d ago", seconds / 86_400),
    }
}

/// What is kept: a file each, that nobody but the person can read. They are
/// notes' texts outside the vault, so only the newest stay, and none for
/// long. The caller keeps none when the person's settings say so.
#[derive(Debug, Clone)]
pub struct Kept {
    folder: PathBuf,
}

impl Kept {
    pub const MOST: usize = 20;
    pub const LONGEST: SignedDuration = SignedDuration::from_hours(7 * 24);

    /// In a folder of its own, made when there is something to keep.
    pub fn new(folder: &Path) -> Self {
        Self { folder: folder.to_owned() }
    }

    pub fn keep(&self, done: &Done, now: Timestamp) -> io::Result<()> {
        if done.written.is_empty() && done.moved.is_none() {
            return Ok(());
        }
        if done.root.to_str().is_none() {
            return Err(io::Error::from(io::ErrorKind::InvalidFilename));
        }
        let mut folder = fs::DirBuilder::new();
        folder.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut folder, 0o700);
        folder.create(&self.folder)?;
        let mut options = File::options();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        // In the order of their names; two in one moment, one after the other.
        let mut number = 0;
        let mut file = loop {
            let name = format!("{:013}-{number:03}.json", done.at.as_millisecond().max(0));
            match options.open(self.folder.join(name)) {
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => number += 1,
                file => break file?,
            }
        };
        file.write_all(done.json().to_string().as_bytes())?;
        self.sweep(now);
        Ok(())
    }

    /// The last thing Overterm did, when it is still kept.
    pub fn last(&self, now: Timestamp) -> Option<Done> {
        self.sweep(now);
        self.files().iter().rev().find_map(|name| {
            let text = fs::read_to_string(self.folder.join(name)).ok()?;
            Done::of_json(&serde_json::from_str(&text).ok()?, name)
        })
    }

    /// Puts back what [`last`](Self::last) gave, once the person said yes,
    /// and forgets it. When it stops on the way, what is left is kept in its
    /// place: it can be put back later, and nothing is twice.
    pub fn put_back(&self, done: &Done, vault: &Vault, now: Timestamp) -> Result<(), Problem> {
        if let Some(refusal) = done.refusal(vault) {
            return Err(Problem::Refused(refusal));
        }
        let mut left = done.clone();
        let result = left.put_back(vault);
        if left != *done {
            self.forget(done);
            // What stopped it matters more than a copy that can't be kept.
            let _ = self.keep(&left, now);
        }
        result
    }

    pub fn forget(&self, done: &Done) {
        if let Some(file) = &done.file {
            let _ = fs::remove_file(self.folder.join(file));
        }
    }

    /// When the person's settings keep none any more.
    pub fn forget_all(&self) -> io::Result<()> {
        for name in self.files() {
            fs::remove_file(self.folder.join(name))?;
        }
        match fs::remove_dir(&self.folder) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    /// Forgets those that are too old or too many. For the caller to do now
    /// and then too: a copy doesn't stay because nothing else was written.
    pub fn sweep(&self, now: Timestamp) {
        let files = self.files();
        let oldest = (now - Self::LONGEST).as_millisecond();
        let too_many = files.len().saturating_sub(Self::MOST);
        for (at, name) in files.iter().enumerate() {
            if at < too_many || moment(name).is_none_or(|moment| moment < oldest) {
                let _ = fs::remove_file(self.folder.join(name));
            }
        }
    }

    /// The oldest first.
    fn files(&self) -> Vec<String> {
        let entries = fs::read_dir(&self.folder).into_iter().flatten().flatten();
        let names = entries.filter_map(|entry| entry.file_name().into_string().ok());
        let mut names: Vec<String> = names.filter(|name| name.ends_with(".json")).collect();
        names.sort();
        names
    }
}

fn moment(file: &str) -> Option<i64> {
    file.split_once('-')?.0.parse().ok()
}
