//! A checkpoint put back.
//!
//! What is asked is what is done: the question is made from a picture of the checkout,
//! and before anything is written another is taken, which has to be the same. That one
//! is a checkpoint, too, and undoes it all. Whatever refuses does so before the first
//! file. Then each file is looked at once more, just before another takes its place or
//! it goes: one that isn't as it was in the picture stays, and the end says so.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs::{self, File, Metadata};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use jiff::Timestamp;
use overterm_platform::process::Cancel;

use crate::store::{Call, Name, Place, parts};
use crate::{Checkpoint, Checkpoints, New, Reason, Trouble};

/// What putting one back would do, for the person to say yes to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    pub place: Place,
    pub to: Checkpoint,
    /// The checkout as it was looked at.
    now: String,
    /// In the order of their names.
    pub files: Vec<Change>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub name: Name,
    pub what: What,
    /// It has this one's place now: the same file, on a disk that doesn't tell capitals
    /// from small letters.
    called: Option<Name>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum What {
    /// It is another one now.
    WrittenBack,
    /// It isn't there any more.
    BroughtBack,
    /// It was made since.
    Removed,
    Left(Why),
}

/// Why something stays as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Why {
    /// It was ignored by the ignore files of then, so it wasn't made since: it came into
    /// view.
    Ignored,
    /// A repository inside the checkout: git has its commit alone.
    Repository,
    /// This system has no file of such a name.
    Name,
}

impl fmt::Display for What {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::WrittenBack => "changed back",
            Self::BroughtBack => "brought back",
            Self::Removed => "removed",
            Self::Left(Why::Ignored) => "left: it was ignored then",
            Self::Left(Why::Repository) => "left: a repository of its own",
            Self::Left(Why::Name) => "left: this computer can't have a file of that name",
        })
    }
}

impl Question {
    pub fn title(&self) -> String {
        format!("Restore the checkout to “{}”?", self.to.title())
    }

    /// What comes before the files while agents work in the checkout: `working` are their
    /// names. The person may say yes all the same.
    pub fn warning(working: &[&str]) -> Option<String> {
        let (who, them) = match working {
            [] => return None,
            [one] => (format!("{one} is"), "it"),
            [some @ .., last] => (format!("{} and {last} are", some.join(", ")), "them"),
        };
        Some(format!(
            "{who} working in this checkout. Stop {them} first: a file that is written while \
             the others are restored stays as it is."
        ))
    }

    /// What comes after them.
    pub const NOTE: &str = "The checkout as it is now is kept as a checkpoint first, so this \
                            can be undone. Your index, commits and stashes are left alone.";

    /// Whether anything would be done at all.
    pub fn does_nothing(&self) -> bool {
        self.files.iter().all(|file| matches!(file.what, What::Left(_)))
    }
}

/// Why nothing was done.
#[derive(Debug)]
pub enum Refused {
    /// The checkout isn't any more what the question was about. This is.
    Changed(Box<Question>),
    /// The person has text in an editor that isn't on the disk: no checkpoint has it.
    Unsaved(Vec<Name>),
    /// A folder on the way is a link now, and leads elsewhere.
    Link(Name),
    /// Something stands in the way that would stay.
    InTheWay {
        name: Name,
        there: Name,
    },
    Trouble(Trouble),
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Nothing was restored: ")?;
        match self {
            Self::Changed(_) => f.write_str("the checkout changed since you were asked."),
            Self::Unsaved(names) => {
                let names: Vec<String> = names.iter().map(Name::shown).collect();
                write!(f, "{} has changes that aren't saved. ", names.join(", "))?;
                f.write_str("Save or discard them first: no checkpoint has them.")
            }
            Self::Link(name) => write!(f, "{} is a link now.", name.shown()),
            Self::InTheWay { name, there } => {
                write!(f, "{} is in the way of {} and would stay.", there.shown(), name.shown())
            }
            Self::Trouble(trouble) => write!(f, "{trouble}"),
        }
    }
}

impl std::error::Error for Refused {}

impl<T: Into<Trouble>> From<T> for Refused {
    fn from(trouble: T) -> Self {
        Self::Trouble(trouble.into())
    }
}

/// What was done, file by file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Done {
    /// It is put back to undo this.
    pub before: Checkpoint,
    pub written: Vec<Name>,
    pub removed: Vec<Name>,
    /// What should have been and wasn't, and why.
    pub left: Vec<(Name, String)>,
}

impl Done {
    /// `3 files restored, 1 removed. a.txt was left: it changed while the others were
    /// restored.`
    pub fn summary(&self) -> String {
        let files = |count: usize| match count {
            1 => "1 file".to_owned(),
            count => format!("{count} files"),
        };
        let mut said =
            format!("{} restored, {} removed.", files(self.written.len()), self.removed.len());
        for (name, why) in &self.left {
            said += &format!(" {} was left: {why}.", name.shown());
        }
        said
    }
}

/// A restore that Overterm didn't live to end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Interrupted {
    /// To finish it, this is put back.
    pub to: Checkpoint,
    /// To undo it, this.
    pub before: Checkpoint,
}

const CHANGED: &str = "it changed while the others were restored";
/// In a store while a restore is under way: the two commits.
const UNDER_WAY: &str = "overterm-restoring";

impl Checkpoints {
    /// What putting `to` back would do. Nothing is written.
    pub fn question(
        &self,
        folder: &Path,
        to: &Checkpoint,
        cancel: &Cancel,
    ) -> Result<Question, Trouble> {
        let place = self.find(folder, cancel)?;
        let _held = place.hold()?;
        place.prepare(&self.runs, cancel)?;
        let now = place.picture(&self.runs, &self.limits, cancel)?;
        self.compare(place, to, now, cancel)
    }

    fn compare(
        &self,
        place: Place,
        to: &Checkpoint,
        now: String,
        cancel: &Cancel,
    ) -> Result<Question, Trouble> {
        let asked = ["diff-tree", "-r", "-z", "--raw", "--no-renames", &now, &to.tree];
        let said = place.run(&self.runs, Call::of(asked), cancel)?;
        let mut files = read(&said);
        leave_repositories(&place.worktree, &mut files);
        let made: Vec<Name> =
            files.iter().filter(|it| it.what == What::Removed).map(|it| it.name.clone()).collect();
        let ignored = self.ignored(&place, &made, &to.tree, cancel)?;
        for file in &mut files {
            if file.what == What::Removed && ignored.contains(&file.name) {
                file.what = What::Left(Why::Ignored);
            }
        }
        same_but_for_capitals(&place.worktree, &mut files);
        Ok(Question { place, to: to.clone(), now, files })
    }

    /// Those that the ignore files in `tree` leave out: git is asked in a folder that
    /// holds nothing but them.
    fn ignored(
        &self,
        place: &Place,
        names: &[Name],
        tree: &str,
        cancel: &Cancel,
    ) -> Result<BTreeSet<Name>, Trouble> {
        if names.is_empty() {
            return Ok(BTreeSet::new());
        }
        let own = tempfile::Builder::new().prefix("overterm-rules-").tempdir_in(&place.store)?;
        let (folder, index) = (own.path().join("files"), own.path().join("index"));
        fs::create_dir(&folder)?;
        let run = |call: Call<'_>| place.run(&self.runs, call.elsewhere(&folder, &index), cancel);
        let said = run(Call::of(["ls-tree", "-r", "-z", "--name-only", "--full-tree", tree]))?;
        let is_rules = |name: &&[u8]| *name == b".gitignore" || name.ends_with(b"/.gitignore");
        let rules: Vec<Name> =
            parts(&said).filter(is_rules).map(|name| Name(name.to_vec())).collect();
        if !rules.is_empty() {
            run(Call::of(["read-tree", tree]))?;
            run(Call::of(["checkout-index", "--force", "-z", "--stdin"]).names(&rules))?;
        }
        let mut asked = Call::of(["check-ignore", "--no-index", "-z", "--stdin"]).names(names);
        // None of them is.
        asked.also = Some(1);
        Ok(parts(&run(asked)?).map(|name| Name(name.to_vec())).collect())
    }

    /// Puts it back, as `question` said, but for the files in `not`. `unsaved` are those
    /// that an editor has changes of which aren't on the disk.
    pub fn restore(
        &self,
        question: &Question,
        not: &BTreeSet<Name>,
        unsaved: &[PathBuf],
        now: Timestamp,
        cancel: &Cancel,
    ) -> Result<Done, Refused> {
        let place = &question.place;
        let _held = place.hold()?;
        place.prepare(&self.runs, cancel)?;
        let does =
            |file: &&Change| !matches!(file.what, What::Left(_)) && !not.contains(&file.name);
        let files: Vec<&Change> = question.files.iter().filter(does).collect();
        let picture = place.picture(&self.runs, &self.limits, cancel)?;
        if picture != question.now {
            let question = self.compare(place.clone(), &question.to, picture, cancel)?;
            return Err(Refused::Changed(Box::new(question)));
        }
        refuse_unsaved(place, &files, unsaved)?;
        refuse_what_is_in_the_way(place, &files)?;

        // Beside the checkout, as git writes them: what is to be, and what was seen.
        let own = tempfile::Builder::new().prefix("overterm-restore-").tempdir_in(&place.store)?;
        let lay = |tree: &str, folder: &str, names: &[Name]| -> Result<PathBuf, Trouble> {
            let (index, folder) = (own.path().join("index"), own.path().join(folder));
            fs::create_dir(&folder)?;
            let run = |call: Call<'_>| {
                place.run(&self.runs, call.elsewhere(&folder, &index), cancel).map(drop)
            };
            run(Call::of(["read-tree", "--reset", tree]))?;
            run(Call::of(["checkout-index", "--force", "-z", "--stdin"]).names(names))?;
            Ok(folder)
        };
        let named = |is: fn(What) -> bool| -> Vec<Name> {
            files.iter().filter(|it| is(it.what)).map(|it| it.name.clone()).collect()
        };
        let wanted = named(|what| what != What::Removed);
        let mut seen = named(|what| what == What::Removed);
        let was_there = files.iter().filter(|it| it.what == What::WrittenBack);
        seen.extend(was_there.map(|it| it.called.as_ref().unwrap_or(&it.name).clone()));
        let wanted = lay(&question.to.tree, "wanted", &wanted)?;
        let seen = lay(&picture, "seen", &seen)?;

        // From here on there is a way back.
        let new = New { tree: &picture, reason: Reason::BeforeRestore, agent: None, now };
        let before = self.commit(place, &new, Some(&question.to), cancel)?;
        let mark = place.store.join(UNDER_WAY);
        overterm_platform::kept::write(
            &mark,
            format!("{}\n{}\n", question.to.id, before.id).as_bytes(),
        )?;
        let mut done = Done { before, written: Vec::new(), removed: Vec::new(), left: Vec::new() };
        let hands = Hands { worktree: &place.worktree, wanted: &wanted, seen: &seen };
        // First what goes: it may be where a folder has to be.
        for file in files.iter().filter(|it| it.what == What::Removed) {
            match hands.remove(&file.name) {
                Ok(()) => done.removed.push(file.name.clone()),
                Err(why) => done.left.push((file.name.clone(), why)),
            }
        }
        for file in files.iter().filter(|it| it.what != What::Removed) {
            match hands.write(file) {
                Ok(()) => done.written.push(file.name.clone()),
                Err(why) => done.left.push((file.name.clone(), why)),
            }
        }
        fs::remove_file(&mark)?;
        Ok(done)
    }

    /// The restore that was under way when Overterm ended.
    pub fn interrupted(
        &self,
        folder: &Path,
        cancel: &Cancel,
    ) -> Result<Option<Interrupted>, Trouble> {
        let place = self.find(folder, cancel)?;
        if !place.is_there() {
            return Ok(None);
        }
        // While it is held, one is under way in truth.
        let _held = place.hold()?;
        let Ok(said) = fs::read_to_string(place.store.join(UNDER_WAY)) else { return Ok(None) };
        let all = self.all(&place, cancel)?;
        let one = |line: Option<&str>| all.iter().find(|it| Some(it.id.as_str()) == line).cloned();
        let mut lines = said.lines();
        let (to, before) = (one(lines.next()), one(lines.next()));
        Ok(to.zip(before).map(|(to, before)| Interrupted { to, before }))
    }

    /// The person was asked, and wants it as it is.
    pub fn leave_interrupted(&self, folder: &Path, cancel: &Cancel) -> Result<(), Trouble> {
        let place = self.find(folder, cancel)?;
        match fs::remove_file(place.store.join(UNDER_WAY)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error.into()),
            _ => Ok(()),
        }
    }
}

/// `diff-tree --raw -z <now> <then>`: `:100644 100755 <id> <id> M`, and the path.
fn read(said: &[u8]) -> Vec<Change> {
    let mut parts = parts(said);
    let mut files = Vec::new();
    while let (Some(about), Some(name)) = (parts.next(), parts.next()) {
        let about = String::from_utf8_lossy(about);
        let mut about = about.trim_start_matches(':').split(' ');
        let (now, then) = (about.next().unwrap_or_default(), about.next().unwrap_or_default());
        let name = Name(name.to_vec());
        const NONE: &str = "000000";
        const REPOSITORY: &str = "160000";
        let what = match (now, then) {
            _ if now == REPOSITORY || then == REPOSITORY => What::Left(Why::Repository),
            _ if name.path().is_none() => What::Left(Why::Name),
            (NONE, _) => What::BroughtBack,
            (_, NONE) => What::Removed,
            _ => What::WrittenBack,
        };
        files.push(Change { name, what, called: None });
    }
    files
}

/// Nothing is written into a repository inside the checkout, nor removed from one: also
/// not where the files were the checkout's before somebody made it, and git takes them
/// for that still.
fn leave_repositories(worktree: &Path, files: &mut [Change]) {
    let mut known = BTreeMap::new();
    let mut is_one = |folder: Name| {
        *known.entry(folder).or_insert_with_key(|folder: &Name| {
            let inside = folder.path().map(|path| worktree.join(path).join(".git"));
            inside.is_some_and(|git| git.symlink_metadata().is_ok())
        })
    };
    for file in files {
        if file.name.above().any(&mut is_one) {
            file.what = What::Left(Why::Repository);
        }
    }
}

/// `Readme.md` that was `README.md`: where the disk takes them for one, the one that goes
/// is the one that comes. Mostly git takes them for one itself, and then the file is
/// written back and keeps the capitals that it has.
fn same_but_for_capitals(worktree: &Path, files: &mut Vec<Change>) {
    let small = |name: &Name| name.shown().to_lowercase();
    let goes: BTreeMap<String, Name> = files
        .iter()
        .filter(|it| it.what == What::Removed)
        .map(|it| (small(&it.name), it.name.clone()))
        .collect();
    let mut called = BTreeSet::new();
    for file in files.iter_mut().filter(|it| it.what == What::BroughtBack) {
        let Some(now) = goes.get(&small(&file.name)) else { continue };
        // git saw no such file, and yet it is there.
        let is_there =
            file.name.path().is_some_and(|it| worktree.join(it).symlink_metadata().is_ok());
        if is_there {
            file.what = What::WrittenBack;
            file.called = Some(now.clone());
            called.insert(now.clone());
        }
    }
    files.retain(|it| it.what != What::Removed || !called.contains(&it.name));
}

fn refuse_unsaved(place: &Place, files: &[&Change], unsaved: &[PathBuf]) -> Result<(), Refused> {
    let is_open = |name: &Name| {
        let path = name.path().map(|path| place.worktree.join(path));
        path.is_some_and(|path| unsaved.iter().any(|it| *it == path || is_one(it, &path)))
    };
    let open: Vec<Name> = files
        .iter()
        .map(|it| it.called.as_ref().unwrap_or(&it.name))
        .filter(|name| is_open(name))
        .cloned()
        .collect();
    if open.is_empty() { Ok(()) } else { Err(Refused::Unsaved(open)) }
}

/// Whether both lead to one file, whatever links are on the way.
fn is_one(one: &Path, other: &Path) -> bool {
    matches!((one.canonicalize(), other.canonicalize()), (Ok(one), Ok(other)) if one == other)
}

fn refuse_what_is_in_the_way(place: &Place, files: &[&Change]) -> Result<(), Refused> {
    let goes: BTreeSet<&Name> =
        files.iter().filter(|it| it.what == What::Removed).map(|it| &it.name).collect();
    for file in files.iter().filter(|it| it.what != What::Removed) {
        for above in file.name.above() {
            let Some(path) = above.path() else { continue };
            match place.worktree.join(path).symlink_metadata() {
                Ok(found) if found.is_symlink() => return Err(Refused::Link(above)),
                Ok(found) if !found.is_dir() && !goes.contains(&above) => {
                    return Err(Refused::InTheWay { name: file.name.clone(), there: above });
                }
                _ => {}
            }
        }
        if let Some(there) = stays_in(place, &file.name, &goes)? {
            return Err(Refused::InTheWay { name: file.name.clone(), there });
        }
    }
    Ok(())
}

/// What would stay in a folder that is where a file has to be: something ignored, or that
/// the person unticked.
fn stays_in(place: &Place, name: &Name, goes: &BTreeSet<&Name>) -> io::Result<Option<Name>> {
    let Some(path) = name.path().map(|path| place.worktree.join(path)) else { return Ok(None) };
    if !path.symlink_metadata().is_ok_and(|found| found.is_dir()) {
        return Ok(None);
    }
    let mut folders = vec![(name.clone(), path)];
    while let Some((name, path)) = folders.pop() {
        for one in fs::read_dir(path)? {
            let one = one?;
            let mut inside = name.0.clone();
            inside.push(b'/');
            inside.extend_from_slice(one.file_name().as_encoded_bytes());
            let inside = Name(inside);
            if one.file_type()?.is_dir() {
                folders.push((inside, one.path()));
            } else if !goes.contains(&inside) {
                return Ok(Some(inside));
            }
        }
    }
    Ok(None)
}

/// Writes and removes in the checkout, one file at a time.
struct Hands<'a> {
    worktree: &'a Path,
    wanted: &'a Path,
    seen: &'a Path,
}

impl Hands<'_> {
    fn remove(&self, name: &Name) -> Result<(), String> {
        let path = self.reach(name)?;
        if !is_as(&path, &self.seen.join(name.path().ok_or(CHANGED)?)).map_err(said)? {
            return Err(CHANGED.to_owned());
        }
        fs::remove_file(&path).map_err(said)?;
        // And the folders that nothing is left in.
        let above: Vec<Name> = name.above().collect();
        for folder in above.iter().rev().filter_map(Name::path) {
            if fs::remove_dir(self.worktree.join(folder)).is_err() {
                break;
            }
        }
        Ok(())
    }

    fn write(&self, file: &Change) -> Result<(), String> {
        let inside = file.name.path().ok_or(CHANGED)?;
        let (path, wanted) = (self.reach(&file.name)?, self.wanted.join(&inside));
        let folder = path.parent().ok_or(CHANGED)?;
        // Folders where files were are empty by now.
        if path.symlink_metadata().is_ok_and(|found| found.is_dir()) {
            remove_empty(&path).map_err(said)?;
        }
        fs::create_dir_all(folder).map_err(said)?;
        let now = match &file.called {
            Some(called) => self.reach(called)?,
            None => path.clone(),
        };
        let there = match now.symlink_metadata() {
            Ok(found) => Some(found),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(said(error)),
        };
        let new = beside(folder, &wanted, there.as_ref()).map_err(said)?;
        // Now, and not before the new one was made: that takes its time.
        let is_as_seen = match file.what {
            What::BroughtBack => now.symlink_metadata().is_err(),
            _ => {
                let seen = file.called.as_ref().unwrap_or(&file.name).path().ok_or(CHANGED)?;
                is_as(&now, &self.seen.join(seen)).map_err(said)?
            }
        };
        if !is_as_seen {
            return Err(CHANGED.to_owned());
        }
        if file.called.is_some() {
            fs::rename(&now, &path).map_err(said)?;
        }
        if file.what == What::BroughtBack {
            // Not over one that came this very moment.
            new.persist_noclobber(&path).map_err(|error| said(error.error))
        } else {
            new.persist(&path).map_err(|error| said(error.error))
        }
    }

    /// Where it is, unless a folder on the way became a link by now.
    fn reach(&self, name: &Name) -> Result<PathBuf, String> {
        for above in name.above().filter_map(|above| above.path()) {
            let found = self.worktree.join(above).symlink_metadata();
            if found.is_ok_and(|found| found.is_symlink()) {
                return Err(CHANGED.to_owned());
            }
        }
        Ok(self.worktree.join(name.path().ok_or(CHANGED)?))
    }
}

fn said(error: io::Error) -> String {
    error.to_string()
}

/// A folder with nothing in it but folders.
fn remove_empty(folder: &Path) -> io::Result<()> {
    for one in fs::read_dir(folder)? {
        remove_empty(&one?.path())?;
    }
    fs::remove_dir(folder)
}

/// A copy of what is wanted in the folder where it is to be: a rename doesn't leave the
/// disk. It has the rights of the one whose place it takes, but for whether it can be run.
fn beside(
    folder: &Path,
    wanted: &Path,
    there: Option<&Metadata>,
) -> io::Result<tempfile::TempPath> {
    let names = || {
        let mut names = tempfile::Builder::new();
        names.prefix(".overterm-");
        names
    };
    let about = wanted.symlink_metadata()?;
    if about.is_symlink() {
        let to = fs::read_link(wanted)?;
        return Ok(names().make_in(folder, |path| link(&to, path))?.into_temp_path());
    }
    let mut new = names().tempfile_in(folder)?;
    io::copy(&mut File::open(wanted)?, &mut new)?;
    let rights = there
        .filter(|there| there.is_file())
        .map_or(about.permissions(), |there| rights(there, &about));
    new.as_file().set_permissions(rights)?;
    Ok(new.into_temp_path())
}

#[cfg(unix)]
fn rights(there: &Metadata, wanted: &Metadata) -> fs::Permissions {
    use std::os::unix::fs::PermissionsExt;
    let mode = there.permissions().mode();
    // Whoever can read it can run it.
    let run = if wanted.permissions().mode() & 0o100 == 0 { 0 } else { (mode & 0o444) >> 2 };
    fs::Permissions::from_mode(mode & !0o111 | run)
}

#[cfg(not(unix))]
fn rights(there: &Metadata, _: &Metadata) -> fs::Permissions {
    there.permissions()
}

#[cfg(unix)]
fn link(to: &Path, at: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(to, at)
}

#[cfg(windows)]
fn link(to: &Path, at: &Path) -> io::Result<()> {
    std::os::windows::fs::symlink_file(to, at)
}

/// Whether the file is still what git saw: the same bytes, or the same link, and as much
/// a program.
fn is_as(file: &Path, seen: &Path) -> io::Result<bool> {
    let about = match file.symlink_metadata() {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        about => about?,
    };
    let was = seen.symlink_metadata()?;
    if about.is_symlink() || was.is_symlink() {
        return Ok(about.is_symlink()
            && was.is_symlink()
            && fs::read_link(file)? == fs::read_link(seen)?);
    }
    if !about.is_file() || about.len() != was.len() || !is_run_alike(&about, &was) {
        return Ok(false);
    }
    let (mut one, mut other) = (File::open(file)?, File::open(seen)?);
    let (mut first, mut second) = (vec![0; 1 << 16], vec![0; 1 << 16]);
    loop {
        let read = one.read(&mut first)?;
        if read == 0 {
            // It may have grown since.
            return Ok(other.read(&mut second)? == 0);
        }
        if other.read_exact(&mut second[..read]).is_err() || first[..read] != second[..read] {
            return Ok(false);
        }
    }
}

#[cfg(unix)]
fn is_run_alike(one: &Metadata, other: &Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    (one.permissions().mode() ^ other.permissions().mode()) & 0o100 == 0
}

#[cfg(not(unix))]
fn is_run_alike(_: &Metadata, _: &Metadata) -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A checkout, what git saw in it and what is wanted: each file with its text, `None`
    /// for one that isn't there.
    fn folders(files: &[(&str, [Option<&str>; 3])]) -> (tempfile::TempDir, [PathBuf; 3]) {
        let folder = tempfile::tempdir().unwrap();
        let folders = ["now", "seen", "wanted"].map(|name| folder.path().join(name));
        for (name, texts) in files {
            for (folder, text) in folders.iter().zip(texts) {
                fs::create_dir_all(folder).unwrap();
                let Some(text) = text else { continue };
                let path = folder.join(name);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, text).unwrap();
            }
        }
        (folder, folders)
    }

    /// Between the picture and this file's turn, somebody was quicker.
    #[test]
    fn what_changed_meanwhile_stays() {
        let (_folder, [now, seen, wanted]) = folders(&[
            ("same.txt", [Some("one"), Some("one"), Some("two")]),
            ("saved.txt", [Some("own"), Some("one"), Some("two")]),
            ("longer.txt", [Some("one and"), Some("one"), Some("two")]),
            ("deleted.txt", [None, Some("one"), Some("two")]),
            ("came.txt", [Some("own"), None, Some("two")]),
            ("back.txt", [None, None, Some("two")]),
            ("x/goes.txt", [Some("one"), Some("one"), None]),
            ("x/stays.txt", [Some("own"), Some("one"), None]),
            ("y/gone.txt", [None, Some("one"), None]),
        ]);
        let hands = Hands { worktree: &now, wanted: &wanted, seen: &seen };
        let write = |name: &str, what| {
            hands.write(&Change { name: name.into(), what, called: None }).map_err(|_| ())
        };
        assert_eq!(write("same.txt", What::WrittenBack), Ok(()));
        assert_eq!(write("back.txt", What::BroughtBack), Ok(()));
        for name in ["saved.txt", "longer.txt", "deleted.txt"] {
            assert_eq!(write(name, What::WrittenBack), Err(()), "{name}");
        }
        assert_eq!(write("came.txt", What::BroughtBack), Err(()));
        assert_eq!(hands.remove(&"x/goes.txt".into()), Ok(()));
        for name in ["x/stays.txt", "y/gone.txt"] {
            assert_eq!(hands.remove(&name.into()), Err(CHANGED.to_owned()), "{name}");
        }
        let text = |name: &str| fs::read_to_string(now.join(name)).ok();
        let names = ["same.txt", "back.txt", "saved.txt", "longer.txt", "deleted.txt", "came.txt"];
        let texts = names.map(text);
        let texts = texts.each_ref().map(Option::as_deref);
        let own = Some("own");
        assert_eq!(texts, [Some("two"), Some("two"), own, Some("one and"), None, own]);
        assert_eq!((text("x/goes.txt"), text("x/stays.txt").as_deref()), (None, own));
        let left = fs::read_dir(&now).unwrap().map(|it| it.unwrap().file_name());
        assert!(left.into_iter().all(|it| !it.to_string_lossy().starts_with(".overterm")));
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_that_became_a_link_meanwhile_isnt_followed() {
        let (folder, [now, seen, wanted]) = folders(&[
            ("x/a.txt", [Some("one"), Some("one"), Some("two")]),
            ("x/b.txt", [Some("one"), Some("one"), None]),
        ]);
        use std::os::unix::fs::PermissionsExt;
        let hands = Hands { worktree: &now, wanted: &wanted, seen: &seen };
        fs::set_permissions(now.join("x/b.txt"), fs::Permissions::from_mode(0o755)).unwrap();
        assert!(hands.remove(&"x/b.txt".into()).is_err(), "it became a program meanwhile");
        let outside = folder.path().join("outside");
        fs::rename(now.join("x"), &outside).unwrap();
        link(&outside, &now.join("x")).unwrap();
        fs::set_permissions(outside.join("b.txt"), fs::Permissions::from_mode(0o644)).unwrap();
        let file = Change { name: "x/a.txt".into(), what: What::WrittenBack, called: None };
        assert!(hands.write(&file).is_err() && hands.remove(&"x/b.txt".into()).is_err());
        assert_eq!(fs::read_to_string(outside.join("a.txt")).unwrap(), "one");
        assert!(outside.join("b.txt").exists());
    }

    #[test]
    fn no_name_leads_out_of_the_checkout() {
        for name in ["../x", "/x", "a/../../x", "", "."] {
            assert_eq!(Name::from(name).path(), None, "{name}");
        }
        let above: Vec<String> = Name::from("a/b/c").above().map(|it| it.shown()).collect();
        assert_eq!(above, ["a", "a/b"]);
    }
}
