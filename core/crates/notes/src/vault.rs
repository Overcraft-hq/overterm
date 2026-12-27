//! A vault's files: which there are, reading them, and writing them so that
//! nothing another program wrote is lost.
//!
//! A vault is Obsidian's folder, not ours: `.obsidian/` is never written, and
//! nothing of Overterm's is kept in it. Files are named by their path in the
//! vault, `Projects/Plan.md`, with `/` on every system, as links name them.

use std::collections::HashSet;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use overterm_platform::trash::{Trash, TrashError};
use overterm_text::{
    Cancel, Change, Document, Edit, Encoding, Finder, Kind as EditKind, MAX_BYTES, OpenError,
    Query, Rope, Save, SaveError, Saved,
};

use crate::access::{self, Access};
use crate::names::{self, Order};
use crate::obsidian::{NewNotePlace, Settings};

/// Deeper than any vault, less than a link that leads round.
const DEEPEST: usize = 64;

/// How long opening a note waits for the cloud to bring it.
const PATIENCE: Duration = Duration::from_secs(15);

/// Why something wasn't done, in words for the person.
#[derive(Debug)]
#[non_exhaustive]
pub enum Problem {
    /// Still in the cloud.
    Away(String),
    Taken(String),
    /// Why a note can't have the name asked for: [`name_problem`]'s words.
    Name(String),
    /// Nothing was written: read it again, and decide again.
    Changed(String),
    /// Why what Overterm did can't be put back:
    /// [`refusal`](crate::undo::Done::refusal)'s words.
    Refused(String),
    Outside(String),
    Obsidians,
    NotText(String),
    Io {
        name: String,
        error: io::Error,
    },
    Trash(TrashError),
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Away(name) => write!(f, "“{name}” is still downloading from iCloud."),
            Self::Taken(name) => write!(f, "There is a note named “{name}” here already."),
            Self::Name(words) | Self::Refused(words) => f.write_str(words),
            Self::Changed(name) => write!(f, "“{name}” changed on disk since it was read."),
            Self::Outside(name) => write!(f, "“{name}” isn't in the vault."),
            Self::Obsidians => f.write_str(
                "“.obsidian” is Obsidian's settings folder: Overterm reads it and writes nothing there.",
            ),
            Self::NotText(name) => write!(f, "“{name}” isn't a text Overterm can write."),
            Self::Io { name, error } => write!(f, "“{name}”: {error}"),
            Self::Trash(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for Problem {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { error, .. } => Some(error),
            Self::Trash(error) => Some(error),
            _ => None,
        }
    }
}

impl Problem {
    fn io(path: &str) -> impl Fn(io::Error) -> Self {
        let name = names::name(path).to_owned();
        move |error| Self::Io { name: name.clone(), error }
    }

    /// The file isn't there.
    pub fn is_not_found(&self) -> bool {
        matches!(self, Self::Io { error, .. } if error.kind() == io::ErrorKind::NotFound)
    }
}

/// A note to open that may have been made just now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Made {
    /// As the disk spells it.
    pub path: String,
    /// The index must be told.
    pub is_new: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Folder,
    Note,
    Drawing,
    Canvas,
    Base,
    Image,
    Audio,
    Video,
    Pdf,
    Other,
}

impl Kind {
    /// A file's, by its name.
    pub fn of(path: &str) -> Self {
        // Before `.md`: a drawing is Markdown too.
        if drawing_name(names::name(path)).is_some() {
            return Self::Drawing;
        }
        match names::extension(path).as_str() {
            "md" => Self::Note,
            "canvas" => Self::Canvas,
            "base" => Self::Base,
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "bmp" | "heic" | "avif" => {
                Self::Image
            }
            "mp3" | "m4a" | "wav" | "ogg" | "flac" | "aac" => Self::Audio,
            "mp4" | "m4v" | "mov" | "webm" | "ogv" => Self::Video,
            "pdf" => Self::Pdf,
            _ => Self::Other,
        }
    }

    /// Whether links, tags and tasks are read from it: a drawing's Markdown
    /// too, as Obsidian does.
    pub fn is_markdown(path: &str) -> bool {
        names::extension(path) == "md"
    }
}

/// `Sketch.excalidraw.md` → `Sketch`.
fn drawing_name(name: &str) -> Option<&str> {
    names::without(name, ".excalidraw.md").or_else(|| names::without(name, ".excalidraw"))
}

/// A file's name as Obsidian shows it: a note without `.md`, a drawing
/// without `.excalidraw.md`, anything else whole.
pub fn title(path: &str) -> &str {
    let name = names::name(path);
    drawing_name(name).unwrap_or_else(|| names::without_md(name))
}

/// A folder or a file of the vault.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub path: String,
    pub kind: Kind,
    pub children: Vec<Item>,
    pub facts: Facts,
    /// Under Obsidian's "Excluded files": not in the panel, but links to it
    /// are found, as in Obsidian.
    pub is_excluded: bool,
}

/// What a file is, apart from what it says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Facts {
    pub modified: SystemTime,
    /// Not every disk knows.
    pub created: Option<SystemTime>,
    /// Unknown for one that is only a placeholder here.
    pub size: Option<u64>,
    /// Only in the cloud: it comes when it is opened.
    pub is_away: bool,
}

impl Default for Facts {
    fn default() -> Self {
        Self { modified: SystemTime::UNIX_EPOCH, created: None, size: None, is_away: false }
    }
}

impl Facts {
    fn of(about: &fs::Metadata) -> Self {
        Self {
            modified: about.modified().unwrap_or(SystemTime::UNIX_EPOCH),
            created: about.created().ok(),
            size: Some(about.len()),
            is_away: access::is_away(about),
        }
    }
}

impl Item {
    pub fn is_folder(&self) -> bool {
        self.kind == Kind::Folder
    }

    pub fn title(&self) -> &str {
        title(&self.path)
    }

    /// Every file in it, in the tree's order.
    pub fn files(&self) -> Vec<&Item> {
        let mut files = Vec::new();
        let mut left = vec![self];
        while let Some(item) = left.pop() {
            if item.is_folder() {
                left.extend(item.children.iter().rev());
            } else {
                files.push(item);
            }
        }
        files
    }

    pub fn notes(&self) -> Vec<&Item> {
        self.files().into_iter().filter(|item| item.kind == Kind::Note).collect()
    }

    /// Without what "Excluded files" lists: what the panel shows.
    #[must_use]
    pub fn shown(&self) -> Item {
        let children = self.children.iter().filter(|item| !item.is_excluded).map(Self::shown);
        Self { children: children.collect(), ..self.clone_alone() }
    }

    /// What has `query` in its name, with the folders around it; all of a
    /// folder whose own name has it and nothing in it does.
    pub fn filtered(&self, query: &str) -> Option<Item> {
        self.filtered_by(&names::plain(query))
    }

    fn filtered_by(&self, query: &str) -> Option<Item> {
        let kept: Vec<Item> =
            self.children.iter().filter_map(|item| item.filtered_by(query)).collect();
        if !kept.is_empty() {
            return Some(Self { children: kept, ..self.clone_alone() });
        }
        names::plain(self.title()).contains(query).then(|| self.clone())
    }

    fn clone_alone(&self) -> Item {
        Item { path: self.path.clone(), children: Vec::new(), ..*self }
    }
}

/// The vault as it was walked.
#[derive(Debug, Clone, PartialEq)]
pub struct Tree {
    /// The vault's own folder, its path being nothing.
    pub root: Item,
    /// Names that aren't Unicode, which no link can say: they are left alone,
    /// and the person can be told.
    pub unnamed: Vec<PathBuf>,
}

#[derive(Debug, Clone)]
pub struct Vault {
    root: PathBuf,
    /// The root with its links followed.
    resolved: PathBuf,
    settings: Settings,
    excluded: Vec<Excluded>,
    access: Arc<dyn Access>,
}

#[derive(Debug, Clone)]
enum Excluded {
    Under(String),
    Matching(Finder),
}

impl Excluded {
    fn new(filter: &str) -> Option<Self> {
        let expression = filter.strip_prefix('/').and_then(|rest| rest.strip_suffix('/'));
        match expression {
            Some(expression) if !expression.is_empty() => {
                let query = Query {
                    text: expression.to_owned(),
                    regex: true,
                    match_case: true,
                    ..Query::default()
                };
                Finder::new(&query).ok().flatten().map(Self::Matching)
            }
            _ => {
                let folder = filter.trim_matches('/');
                (!folder.is_empty()).then(|| Self::Under(folder.to_owned()))
            }
        }
    }

    fn holds(&self, path: &str) -> bool {
        match self {
            Self::Under(folder) => names::is_within(path, folder),
            Self::Matching(finder) => {
                finder.find_next(&Rope::from_str(path), 0, &Cancel::default()).is_some()
            }
        }
    }
}

impl Vault {
    /// The vault at `root`, with its settings as they are now. The folder may
    /// not be there yet: the first write makes it.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self::with_access(root, access::system())
    }

    pub fn with_access(root: impl Into<PathBuf>, access: Arc<dyn Access>) -> Self {
        let root = root.into();
        let resolved = resolved(&root);
        let settings = Settings::read(&root);
        let excluded = settings.excluded.iter().filter_map(|it| Excluded::new(it)).collect();
        Self { root, resolved, settings, excluded, access }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn name(&self) -> String {
        self.root.file_name().unwrap_or_default().to_string_lossy().into_owned()
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    // Paths

    /// Where `path` is on the disk. A path that isn't one of the vault's is
    /// refused: `..`, a drive, or a `\` where that parts folders.
    pub fn place(&self, path: &str) -> Result<PathBuf, Problem> {
        let mut place = self.root.clone();
        for part in path.split('/').filter(|_| !path.is_empty()) {
            let mut components = Path::new(part).components();
            let is_name =
                matches!(components.next(), Some(Component::Normal(name)) if name == part);
            if !is_name || components.next().is_some() || part.contains('\0') {
                return Err(Problem::Outside(path.to_owned()));
            }
            place.push(part);
        }
        Ok(place)
    }

    /// The vault's own path of a file; None for one outside it.
    pub fn path_of(&self, place: &Path) -> Option<String> {
        let joined = |inside: &Path| {
            let parts: Option<Vec<&str>> = inside
                .components()
                .map(|component| match component {
                    Component::Normal(name) => name.to_str(),
                    _ => None,
                })
                .collect();
            parts.map(|parts| parts.join("/"))
        };
        if let Ok(inside) = place.strip_prefix(&self.root) {
            return joined(inside);
        }
        joined(resolved(place).strip_prefix(&self.resolved).ok()?)
    }

    /// Where `path` is, when Overterm may write it: in the vault, and not in
    /// Obsidian's folder, by its own name or by way of a link.
    fn place_to_write(&self, path: &str) -> Result<PathBuf, Problem> {
        let place = self.place(path)?;
        if path.is_empty() {
            return Err(Problem::Outside(self.name()));
        }
        // Windows drops the dots and spaces a name ends with.
        let is_obsidians =
            |part: &str| part.trim_end_matches(['.', ' ']).eq_ignore_ascii_case(".obsidian");
        let own = resolved(&self.root.join(".obsidian"));
        if path.split('/').any(is_obsidians) || resolved(&place).starts_with(own) {
            return Err(Problem::Obsidians);
        }
        Ok(place)
    }

    pub fn may_write(&self, path: &str) -> bool {
        self.place_to_write(path).is_ok()
    }

    /// Where a new note goes, as Obsidian's "Default location for new notes"
    /// says; `current` is the note that is open.
    pub fn folder_for_new_note(&self, current: Option<&str>) -> String {
        match self.settings.new_note_place {
            NewNotePlace::Current => current.map(names::folder).unwrap_or_default().to_owned(),
            NewNotePlace::Folder => {
                names::standardized(&self.settings.new_note_folder).unwrap_or_default()
            }
            NewNotePlace::Root => String::new(),
        }
    }

    /// Where a picture pasted into `note` goes, as "Default location for new
    /// attachments" says.
    pub fn folder_for_attachment(&self, note: &str) -> String {
        let setting = self.settings.attachment_folder.as_str();
        let folder = match setting.strip_prefix('.') {
            Some(rest) if rest.is_empty() || rest.starts_with('/') => {
                format!("{}{rest}", names::folder(note))
            }
            _ => setting.to_owned(),
        };
        names::standardized(&folder).unwrap_or_default()
    }

    pub fn is_excluded(&self, path: &str) -> bool {
        self.excluded.iter().any(|excluded| excluded.holds(path))
    }

    /// Whether a watcher's change here is none of the vault's: Obsidian's
    /// folder, a trash, a file being written.
    pub fn is_hidden(path: &str) -> bool {
        path.split('/').any(|name| name.starts_with('.') && placeholder_name(name).is_none())
    }

    // The tree

    /// The folders and files, Obsidian's way: folders first, each by name as
    /// the Finder sorts them, what starts with a dot left out. A file only in
    /// the cloud is under its own name. A folder that is a link is followed
    /// where Obsidian follows it: out of the vault, to where no other leads.
    pub fn tree(&self) -> Tree {
        let mut walk = Walk { vault: self, links: Vec::new(), unnamed: Vec::new() };
        let children = walk.folder(&self.root, "", 0, false);
        let root = Item {
            path: String::new(),
            kind: Kind::Folder,
            children,
            facts: Facts::default(),
            is_excluded: false,
        };
        Tree { root, unnamed: walk.unnamed }
    }

    /// A file or folder of the vault as it is now; None when there is none.
    pub fn item(&self, path: &str) -> Option<Item> {
        if Self::is_hidden(path) {
            return None;
        }
        let place = self.place(path).ok()?;
        let is_excluded = self.is_excluded(path);
        let item = |kind, facts, children| {
            Some(Item { path: path.to_owned(), kind, children, facts, is_excluded })
        };
        let Ok(about) = fs::metadata(&place) else {
            let about = fs::symlink_metadata(placeholder(&place)).ok()?;
            return item(Kind::of(path), placeholder_facts(&about), Vec::new());
        };
        if about.is_dir() {
            let mut walk = Walk { vault: self, links: Vec::new(), unnamed: Vec::new() };
            if fs::symlink_metadata(&place).is_ok_and(|about| about.is_symlink())
                && !walk.may_follow(&place)
            {
                return None;
            }
            let children = walk.folder(&place, path, path.split('/').count(), is_excluded);
            return item(Kind::Folder, Facts::of(&about), children);
        }
        item(Kind::of(path), Facts::of(&about), Vec::new())
    }

    /// Whether something is there, here or in the cloud.
    pub fn exists(&self, path: &str) -> bool {
        self.place(path).is_ok_and(|place| {
            fs::symlink_metadata(&place).is_ok()
                || fs::symlink_metadata(placeholder(&place)).is_ok()
        })
    }

    /// Whether two paths are one file: on most disks a name in other case is.
    pub fn is_same_file(&self, one: &str, other: &str) -> bool {
        let (Ok(one), Ok(other)) = (self.place(one), self.place(other)) else { return false };
        is_same(&one, &other)
    }

    // Reading and writing

    /// What a note says. One that is only in the cloud is asked for and waited
    /// for, some seconds at most: never call it on the interface's thread, nor
    /// to go over the vault ([`Vault::read_if_here`]).
    pub fn read(&self, path: &str) -> Result<String, Problem> {
        let place = self.place(path)?;
        self.fetch(path, &place)?;
        let mut text = Ok(None);
        self.access.read(&place, &mut |place| text = text_of(place)).map_err(Problem::io(path))?;
        text.map_err(Problem::io(path))?.ok_or_else(|| Problem::NotText(title(path).to_owned()))
    }

    /// What a note says, when that is on this disk: a search over the vault
    /// must not fetch every note the system put away. Nor does it ask others
    /// to wait, which takes a millisecond a note.
    pub fn read_if_here(&self, path: &str) -> Option<String> {
        let place = self.place(path).ok()?;
        if access::is_away(&fs::metadata(&place).ok()?) {
            return None;
        }
        text_of(&place).ok().flatten()
    }

    /// Whether a file is only in the cloud: named here, and not on this disk.
    pub fn is_away(&self, path: &str) -> bool {
        self.place(path).is_ok_and(|place| is_away(&place))
    }

    fn fetch(&self, path: &str, place: &Path) -> Result<(), Problem> {
        if !is_away(place) {
            return Ok(());
        }
        let asked = self.access.fetch(place);
        if asked.is_err() && fs::metadata(place).is_ok() {
            // Not iCloud's: its name is here, and reading it brings the text.
            return Ok(());
        }
        asked.map_err(Problem::io(path))?;
        let started = Instant::now();
        while is_away(place) {
            if started.elapsed() > PATIENCE {
                return Err(Problem::Away(title(path).to_owned()));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Ok(())
    }

    /// Writes `after` where `before` was read, whole or not at all, in the
    /// encoding it has. When the file says something else by now, nothing is
    /// written: [`Problem::Changed`].
    pub fn write(&self, path: &str, before: &str, after: &str) -> Result<(), Problem> {
        self.edit(path, |text| if text == before { Ok(after.to_owned()) } else { Err(()) })?
            .map(drop)
            .map_err(|()| Problem::Changed(title(path).to_owned()))
    }

    /// Reads a note, changes it, and writes it, with nobody between. What
    /// `change` refuses is not written. Returns what the note said, and says.
    pub fn edit<E>(
        &self,
        path: &str,
        mut change: impl FnMut(&str) -> Result<String, E>,
    ) -> Result<Result<(String, String), E>, Problem> {
        let place = self.place_to_write(path)?;
        self.fetch(path, &place)?;
        let mut done = Err(Problem::Changed(title(path).to_owned()));
        self.access
            .write(&place, &mut |place| done = edited(path, place, &mut change))
            .map_err(Problem::io(path))?;
        done
    }

    /// Runs an editor's save of a note, as every other write.
    pub fn save(&self, path: &str, save: Save) -> Result<Saved, SaveError> {
        let refused = |problem: Problem| SaveError::Io(io::Error::other(problem.to_string()));
        let place = self.place_to_write(path).map_err(refused)?;
        let mut save = Some(save);
        let mut done = None;
        self.access
            .write(&place, &mut |_| done = save.take().map(Save::run))
            .map_err(SaveError::Io)?;
        done.unwrap_or_else(|| Err(SaveError::Io(io::ErrorKind::Interrupted.into())))
    }

    /// A new file, its folders made; never over one that is there, here or in
    /// the cloud.
    pub fn add(&self, path: &str, contents: &[u8]) -> Result<(), Problem> {
        let place = self.place_to_write(path)?;
        let taken = || Problem::Taken(title(path).to_owned());
        let failed = Problem::io(path);
        if self.exists(path) {
            return Err(taken());
        }
        let folder = place.parent().unwrap_or(&self.root).to_owned();
        fs::create_dir_all(&folder).map_err(&failed)?;
        let mut done = Ok(());
        self.access
            .write(&place, &mut |place| done = add(&folder, place, contents))
            .map_err(&failed)?;
        done.map_err(|error| match error.kind() {
            io::ErrorKind::AlreadyExists => taken(),
            _ => failed(error),
        })
    }

    /// The note at `path`, made with what `text` says when it isn't there;
    /// one that is there is never written over.
    pub fn ensure(
        &self,
        path: &str,
        text: impl FnOnce() -> Result<String, Problem>,
    ) -> Result<Made, Problem> {
        self.place_to_write(path)?;
        if let Some(path) = self.spelled(path) {
            return Ok(Made { path, is_new: false });
        }
        let is_new = match self.add(path, text()?.as_bytes()) {
            // Another program was quicker.
            Err(Problem::Taken(_)) => false,
            done => done.map(|()| true)?,
        };
        Ok(Made { path: path.to_owned(), is_new })
    }

    pub fn add_folder(&self, path: &str) -> Result<(), Problem> {
        let place = self.place_to_write(path)?;
        if self.exists(path) {
            return Err(Problem::Taken(names::name(path).to_owned()));
        }
        fs::create_dir_all(place).map_err(Problem::io(path))
    }

    /// Gives a file or folder another path, never one that is taken; its own
    /// in other case it may have. The links to it are [`rename`](crate::rename)'s.
    pub fn rename(&self, from: &str, to: &str) -> Result<(), Problem> {
        let (old, new) = (self.place_to_write(from)?, self.place_to_write(to)?);
        let taken = || Problem::Taken(title(to).to_owned());
        if names::is_within(to, from) && to != from {
            return Err(Problem::Outside(to.to_owned()));
        }
        if self.exists(to) && !self.is_same_file(from, to) {
            return Err(taken());
        }
        let failed = Problem::io(from);
        self.fetch(from, &old)?;
        fs::create_dir_all(new.parent().unwrap_or(&self.root)).map_err(&failed)?;
        let mut done = Ok(true);
        self.access
            .rename(&old, &new, &mut |old, new| {
                // Again, for that may have taken a while: a rename would put
                // it over what came meanwhile.
                let is_free = fs::symlink_metadata(new).is_err() || is_same(old, new);
                done = if is_free { fs::rename(old, new).map(|()| true) } else { Ok(false) };
            })
            .map_err(&failed)?;
        if done.map_err(failed)? { Ok(()) } else { Err(taken()) }
    }

    /// Moves a file or folder to the trash; returns where it is there.
    pub fn put_away(&self, path: &str, trash: &Trash) -> Result<PathBuf, Problem> {
        let place = self.place_to_write(path)?;
        let mut done = Ok(PathBuf::new());
        self.access
            .write(&place, &mut |place| done = trash.put(place))
            .map_err(Problem::io(path))?;
        done.map_err(Problem::Trash)
    }

    // Names

    /// The path of a new note called `name` in `folder`, or why there can be
    /// none.
    pub fn new_note(&self, name: &str, folder: &str) -> Result<String, Problem> {
        let name = name.trim();
        if let Some(problem) = name_problem(names::without_md(name), cfg!(windows)) {
            return Err(Problem::Name(problem));
        }
        let path = joined(folder, &format!("{}.md", names::without_md(name)));
        match self.named_like(&path) {
            Some(_) => Err(Problem::Taken(title(&path).to_owned())),
            None => Ok(path),
        }
    }

    /// The first of `Untitled.md`, `Untitled 1.md`… that nothing in `folder`
    /// is called. No extension is a folder's.
    pub fn free_name(&self, base: &str, extension: &str, folder: &str) -> String {
        let ending = if extension.is_empty() { String::new() } else { format!(".{extension}") };
        let taken: HashSet<String> = self.names_in(folder).map(|name| names::key(&name)).collect();
        let numbered = (1..).map(|number| format!("{base} {number}{ending}"));
        let mut names = std::iter::once(format!("{base}{ending}")).chain(numbered);
        let free = names.find(|name| !taken.contains(&names::key(name)));
        joined(folder, &free.unwrap_or_default())
    }

    /// `path` as the disk spells it, when something is there: whatever case
    /// and however its accents are written.
    pub fn spelled(&self, path: &str) -> Option<String> {
        path.split('/').try_fold(String::new(), |folder, name| {
            self.named_like(&joined(&folder, name)).map(|name| joined(&folder, &name))
        })
    }

    /// The file beside `path` whose name is the same but for case and how its
    /// accents are written. Where the disk tells them apart links still
    /// can't, nor can the other computers the vault is on.
    fn named_like(&self, path: &str) -> Option<String> {
        let wanted = names::key(names::name(path));
        let like = self.names_in(names::folder(path)).filter(|name| names::key(name) == wanted);
        like.min_by_key(|name| name != names::name(path))
    }

    /// What is in a folder, a placeholder by the name of its file.
    fn names_in(&self, folder: &str) -> impl Iterator<Item = String> + use<> {
        let entries = self.place(folder).ok().and_then(|place| fs::read_dir(place).ok());
        entries.into_iter().flatten().flatten().filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            Some(placeholder_name(&name).map(str::to_owned).unwrap_or(name))
        })
    }
}

/// `name` in `folder`; nothing is the vault's own.
fn joined(folder: &str, name: &str) -> String {
    if folder.is_empty() { name.to_owned() } else { format!("{folder}/{name}") }
}

/// Why a note can't be called `name`, given without `.md`: what Obsidian
/// refuses in a file's name, and what breaks a link to it. On Windows also
/// the names it keeps for itself.
pub fn name_problem(name: &str, is_windows: bool) -> Option<String> {
    const REFUSED: &str = "*\"\\/<>:|?#^[]";
    if name.trim().is_empty() {
        return Some("A name, please.".to_owned());
    }
    if name.starts_with('.') {
        return Some("A name starting with a dot would be hidden.".to_owned());
    }
    if let Some(bad) = name.chars().find(|char| REFUSED.contains(*char) || char.is_control()) {
        let bad = if bad.is_control() { "a line's end".to_owned() } else { format!("“{bad}”") };
        return Some(format!("A note's name can't have {bad} in it."));
    }
    // `NUL.md` is the device too, and so was `Nul .md`.
    let stem = name.split('.').next().unwrap_or(name).trim_end().to_ascii_uppercase();
    let is_port = |name: &str| {
        let number = stem.strip_prefix(name).map(|rest| rest.chars().collect::<Vec<_>>());
        matches!(number.as_deref(), Some(['1'..='9' | '¹' | '²' | '³']))
    };
    let is_reserved = matches!(&*stem, "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || is_port("COM")
        || is_port("LPT");
    (is_windows && is_reserved).then(|| format!("Windows keeps the name “{name}” for itself."))
}

/// `.Note.md.icloud` → `Note.md`.
fn placeholder_name(name: &str) -> Option<&str> {
    name.strip_prefix('.')?.strip_suffix(".icloud").filter(|name| !name.is_empty())
}

fn placeholder(place: &Path) -> PathBuf {
    let name = place.file_name().unwrap_or_default().to_string_lossy();
    place.with_file_name(format!(".{name}.icloud"))
}

/// A placeholder's dates and size are its own, not the file's.
fn placeholder_facts(about: &fs::Metadata) -> Facts {
    Facts { created: None, size: None, is_away: true, ..Facts::of(about) }
}

/// `path` with its links followed; of what isn't there yet, the folder it
/// will be in.
pub(crate) fn resolved(path: &Path) -> PathBuf {
    let mut missing = Vec::new();
    let mut there = path;
    loop {
        if let Ok(resolved) = there.canonicalize() {
            return missing.iter().rev().fold(resolved, |path, name| path.join(name));
        }
        // Ends: `parent` has one name fewer each time.
        let (Some(name), Some(parent)) = (there.file_name(), there.parent()) else {
            return path.to_owned();
        };
        missing.push(name);
        there = parent;
    }
}

/// Whether both are there and one: on most disks a name in other case is.
fn is_same(one: &Path, other: &Path) -> bool {
    one.canonicalize().is_ok_and(|one| other.canonicalize().is_ok_and(|other| one == other))
}

fn is_away(place: &Path) -> bool {
    match fs::metadata(place) {
        Ok(about) => access::is_away(&about),
        Err(_) => fs::symlink_metadata(placeholder(place)).is_ok(),
    }
}

/// A file's text; None when it isn't one.
pub(crate) fn text_of(place: &Path) -> io::Result<Option<String>> {
    if fs::metadata(place)?.len() > MAX_BYTES {
        return Ok(None);
    }
    Ok(decoded(fs::read(place)?))
}

fn decoded(bytes: Vec<u8>) -> Option<String> {
    let is_plain = !bytes.contains(&0) && !bytes.starts_with("\u{feff}".as_bytes());
    match String::from_utf8(bytes) {
        Ok(text) if is_plain => Some(text),
        Ok(text) => Encoding::decode(text.into_bytes()).map(|(text, _)| text.to_string()),
        Err(error) => Encoding::decode(error.into_bytes()).map(|(text, _)| text.to_string()),
    }
}

fn edited<E>(
    path: &str,
    place: &Path,
    change: &mut dyn FnMut(&str) -> Result<String, E>,
) -> Result<Result<(String, String), E>, Problem> {
    let not_text = || Problem::NotText(title(path).to_owned());
    let mut document = Document::open(place).map_err(|error| match error {
        OpenError::Io(error) => Problem::io(path)(error),
        _ => not_text(),
    })?;
    let before = document.buffer().text().to_string();
    let after = match change(&before) {
        Ok(after) => after,
        Err(refused) => return Ok(Err(refused)),
    };
    if after == before {
        return Ok(Ok((before, after)));
    }
    if document.read_only().is_some() {
        return Err(not_text());
    }
    let change = Change { range: 0..before.len(), text: after.clone() };
    let edit = Edit { changes: vec![change], selections: Vec::new() };
    document.buffer_mut().edit(edit, EditKind::Command, &[]).map_err(|_| not_text())?;
    let saved = document.save().and_then(Save::run);
    saved.map(|_| Ok((before, after))).map_err(|error| match error {
        SaveError::Conflict(_) => Problem::Changed(title(path).to_owned()),
        SaveError::Io(error) => Problem::io(path)(error),
        _ => not_text(),
    })
}

/// Written whole beside its place, then named: nobody sees half of it, and a
/// file made there meanwhile stays.
fn add(folder: &Path, place: &Path, contents: &[u8]) -> io::Result<()> {
    use std::io::Write;
    let mut new = tempfile::Builder::new();
    new.prefix(".overterm-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        // Less what the person's umask takes.
        new.permissions(fs::Permissions::from_mode(0o666));
    }
    let mut new = new.tempfile_in(folder)?;
    new.write_all(contents)?;
    new.as_file().sync_all()?;
    match new.persist_noclobber(place) {
        Ok(_) => return Ok(()),
        Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => return Err(error.error),
        // Some disks, a memory stick's or a server's, can't give a file a name
        // only where nothing has it. There it is written in its place.
        Err(_) => {}
    }
    let mut file = fs::File::options().write(true).create_new(true).open(place)?;
    let written = file.write_all(contents).and_then(|()| file.sync_all());
    if written.is_err() {
        let _ = fs::remove_file(place);
    }
    written
}

struct Walk<'a> {
    vault: &'a Vault,
    /// Where the links that were followed lead.
    links: Vec<PathBuf>,
    unnamed: Vec<PathBuf>,
}

impl Walk<'_> {
    fn folder(&mut self, place: &Path, path: &str, depth: usize, is_excluded: bool) -> Vec<Item> {
        if depth >= DEEPEST {
            return Vec::new();
        }
        let Ok(entries) = fs::read_dir(place) else { return Vec::new() };
        let mut items: Vec<Item> = Vec::new();
        for entry in entries.flatten() {
            let Ok(name) = entry.file_name().into_string() else {
                self.unnamed.push(entry.path());
                continue;
            };
            let real = placeholder_name(&name);
            if name.starts_with('.') && real.is_none() {
                continue;
            }
            let own = real.unwrap_or(&name);
            let path = if path.is_empty() { own.to_owned() } else { format!("{path}/{own}") };
            let is_excluded = is_excluded || self.vault.is_excluded(&path);
            let Ok(mut about) = entry.metadata() else { continue };
            if real.is_some() {
                let (kind, facts) = (Kind::of(&path), placeholder_facts(&about));
                items.push(Item { path, kind, children: Vec::new(), facts, is_excluded });
                continue;
            }
            let place = entry.path();
            if about.is_symlink() {
                // One that leads nowhere is no file.
                let Ok(there) = fs::metadata(&place) else { continue };
                if there.is_dir() && !self.may_follow(&place) {
                    continue;
                }
                about = there;
            }
            let (kind, children) = if about.is_dir() {
                (Kind::Folder, self.folder(&place, &path, depth + 1, is_excluded))
            } else {
                (Kind::of(&path), Vec::new())
            };
            items.push(Item { path, kind, children, facts: Facts::of(&about), is_excluded });
        }
        items.sort_by_cached_key(|item| (!item.is_folder(), Order::of(item.title())));
        items
    }

    /// Whether a folder that is a link leads where nothing else does: neither
    /// into the vault nor around it, nor to what another link shows.
    fn may_follow(&mut self, link: &Path) -> bool {
        let Ok(to) = link.canonicalize() else { return false };
        let is_near = |known: &PathBuf| known.starts_with(&to) || to.starts_with(known);
        if is_near(&self.vault.resolved) || self.links.iter().any(is_near) {
            return false;
        }
        self.links.push(to);
        true
    }
}
