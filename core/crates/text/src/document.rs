//! A text and its file, and the two rules between them: an unsaved edit is
//! never dropped, and someone else's change never written over, unless the
//! person says so.
//!
//! What touches the disk is a value to run on another thread — a clone of the
//! [`TextFile`] to look, a [`Save`] to write — and what comes back is given to
//! the document.

use std::fmt;
use std::io;
use std::path::PathBuf;

use ropey::Rope;

use crate::buffer::{Applied, Buffer, State};
use crate::edit::Selection;
use crate::file::{Disk, Encoding, Loaded, OpenError, TextFile};

/// Someone else changed the file, and there is something to lose here. Shown
/// to the person, whose answer is a [`Resolution`].
#[derive(Debug, Clone)]
pub struct Conflict {
    theirs: Loaded,
}

impl Conflict {
    /// What the file holds now, to show beside ours.
    pub fn theirs(&self) -> &Rope {
        &self.theirs.text
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resolution {
    /// The next save writes over what the file held when it was asked — and
    /// over nothing newer.
    KeepMine,
    /// The file's text comes in as one edit: undo brings ours back.
    TakeTheirs,
}

/// What came of a look at the disk.
#[derive(Debug)]
pub enum Outcome {
    Nothing,
    /// Nothing unsaved was here: the file's text came in, as an edit that can
    /// be undone.
    Reloaded(Applied),
    Ask(Conflict),
    /// The file is gone, or isn't a text any more. Ours stays, unsaved.
    Lost,
}

#[derive(Debug)]
#[non_exhaustive]
pub enum SaveError {
    /// Someone else changed it since. Nothing was written.
    Conflict(Box<Conflict>),
    /// Someone else put there what can't be read as text. Nothing was written.
    NotText,
    /// Another file has the name that was asked for. Nothing was written: to
    /// replace it is the person's to say.
    Taken,
    /// No file to write, or a text that may not be written: why.
    ReadOnly(&'static str),
    Io(io::Error),
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Conflict(_) => f.write_str("The file changed on disk since it was opened."),
            Self::NotText => f.write_str("The file on disk isn't a text any more."),
            Self::Taken => f.write_str("There is a file of that name already."),
            Self::ReadOnly(why) => f.write_str(why),
            Self::Io(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for SaveError {}

/// A save on its way: the text as it was when it was asked for.
#[derive(Debug)]
pub struct Save {
    file: TextFile,
    text: Rope,
    state: State,
    /// It is to go to another place than it is from.
    moves: Option<Moves>,
}

#[derive(Debug)]
struct Moves {
    from: TextFile,
    /// The person said yes to losing the file that is there.
    replaces: bool,
}

/// A save that was made, for [`Document::saved`].
#[derive(Debug)]
pub struct Saved {
    file: TextFile,
    state: State,
}

impl Save {
    /// Looks at the file, and writes it if nobody else has. Off the
    /// interface's thread.
    pub fn run(mut self) -> Result<Saved, SaveError> {
        match &self.moves {
            // Its own file by another name: a link to it, or on most disks the
            // same name in other capitals.
            Some(Moves { from, .. }) if from.is_at(self.file.path()) => {
                look(from)?;
                self.file = from.named(self.file.path()).map_err(SaveError::Io)?;
            }
            Some(Moves { replaces, .. }) => match std::fs::metadata(self.file.path()) {
                Ok(there) if !there.is_file() => {
                    let is = if there.is_dir() { "is a folder" } else { "isn't a file" };
                    let why = format!("What has that name already {is}.");
                    return Err(SaveError::Io(io::Error::other(why)));
                }
                Ok(_) if !replaces => return Err(SaveError::Taken),
                Ok(_) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(SaveError::Io(error)),
            },
            None => look(&self.file)?,
        }
        self.file.write(&self.text).map_err(SaveError::Io)?;
        Ok(Saved { file: self.file, state: self.state })
    }
}

/// Whether it may be written, for all that others did to it.
fn look(file: &TextFile) -> Result<(), SaveError> {
    match file.look() {
        Ok(Disk::Same) => Ok(()),
        Ok(Disk::Changed(theirs)) => Err(SaveError::Conflict(Box::new(Conflict { theirs }))),
        // Deleted: it is made again. Anything else there stays.
        Ok(Disk::Lost) if !file.path().exists() => Ok(()),
        Err(OpenError::Io(error)) => Err(SaveError::Io(error)),
        Ok(Disk::Lost) | Err(_) => Err(SaveError::NotText),
    }
}

/// A text, and the file it is from — none for one that lives here only (a
/// console, a cluster object), which is edited like any other and never
/// written.
#[derive(Debug, Clone, Default)]
pub struct Document {
    buffer: Buffer,
    file: Option<TextFile>,
    /// The file is gone: the text is nowhere else.
    is_lost: bool,
}

impl Document {
    pub fn open(path: impl Into<PathBuf>) -> Result<Self, OpenError> {
        let (file, text) = TextFile::open(path)?;
        Ok(Self { buffer: Buffer::new(text), file: Some(file), is_lost: false })
    }

    pub fn without_file(text: impl Into<Rope>) -> Self {
        Self { buffer: Buffer::new(text), file: None, is_lost: false }
    }

    pub fn buffer(&self) -> &Buffer {
        &self.buffer
    }

    pub fn buffer_mut(&mut self) -> &mut Buffer {
        &mut self.buffer
    }

    /// Closing it would lose something: asked about first.
    pub fn is_unsaved(&self) -> bool {
        self.file.is_some() && (self.is_lost || self.buffer.is_edited())
    }

    pub fn file(&self) -> Option<&TextFile> {
        self.file.as_ref()
    }

    /// Why it can't be edited, if it can't: the view takes no typing then.
    pub fn read_only(&self) -> Option<&'static str> {
        self.file.as_ref().and_then(|file| file.encoding().read_only())
    }

    pub fn moved_to(&mut self, path: impl Into<PathBuf>) {
        if let Some(file) = &mut self.file {
            file.moved_to(path);
        }
    }

    /// To run on another thread; then [`Document::saved`].
    pub fn save(&mut self) -> Result<Save, SaveError> {
        let file = self.file.clone().ok_or(SaveError::ReadOnly("Nothing here to save"))?;
        self.save_to(file, None)
    }

    /// Under another name, which the document follows once it is written. A
    /// file that is there is [`SaveError::Taken`], unless this `replaces` it:
    /// the person has said so.
    pub fn save_as(&mut self, path: impl Into<PathBuf>, replaces: bool) -> Result<Save, SaveError> {
        let from = self.file.clone().ok_or(SaveError::ReadOnly("Nothing here to save"))?;
        let file = TextFile::to_be_made(path, from.encoding());
        self.save_to(file, Some(Moves { from, replaces }))
    }

    fn save_to(&mut self, file: TextFile, moves: Option<Moves>) -> Result<Save, SaveError> {
        if let Some(why) = file.encoding().read_only() {
            return Err(SaveError::ReadOnly(why));
        }
        // What is typed from now on isn't in what is written.
        self.buffer.end_step();
        let (text, state) = (self.buffer.text().clone(), self.buffer.state());
        Ok(Save { file, text, state, moves })
    }

    /// The file has what was written; what was typed since is still unsaved.
    pub fn saved(&mut self, saved: Saved) {
        self.file = Some(saved.file);
        self.is_lost = false;
        self.buffer.mark_saved(saved.state);
    }

    /// What [`TextFile::look`] found. Looks and saves of one document are run
    /// one after another: a look that began before a save would take it for
    /// someone else's.
    pub fn looked(&mut self, disk: Disk, selections: &[Selection]) -> Outcome {
        self.is_lost = matches!(disk, Disk::Lost);
        match disk {
            Disk::Same => Outcome::Nothing,
            Disk::Lost => Outcome::Lost,
            // The same text came to both: nothing to ask.
            Disk::Changed(theirs)
                if self.buffer.is_edited() && theirs.text != *self.buffer.text() =>
            {
                Outcome::Ask(Conflict { theirs })
            }
            Disk::Changed(theirs) => Outcome::Reloaded(self.take(&theirs, selections)),
        }
    }

    /// The person's answer; what changed here, if anything.
    pub fn resolve(
        &mut self,
        conflict: &Conflict,
        resolution: Resolution,
        selections: &[Selection],
    ) -> Option<Applied> {
        match resolution {
            Resolution::KeepMine => {
                if let Some(file) = &mut self.file {
                    file.stamp = Some(conflict.theirs.stamp.clone());
                }
                self.buffer.mark_unsaved();
                None
            }
            Resolution::TakeTheirs => Some(self.take(&conflict.theirs, selections)),
        }
    }

    fn take(&mut self, theirs: &Loaded, selections: &[Selection]) -> Applied {
        let applied = self.buffer.replace_all(&theirs.text, selections);
        self.buffer.mark_saved(self.buffer.state());
        if let Some(file) = &mut self.file {
            file.follow(theirs);
        }
        applied
    }

    pub fn encoding(&self) -> Encoding {
        self.file.as_ref().map(TextFile::encoding).unwrap_or_default()
    }
}
