use std::fs::File;
use std::io::{self, PipeReader, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use overterm_platform::process::Processes;
use overterm_reader::wire::{In, send, sound};
use overterm_reader::{Bounds, Cancel, Ended, Lost, Program, Room, Started, plain, size};
use overterm_typefaces::Installed;

use super::answer::{Question, Request};
use super::{FILE, PAGES, Password, said};
use crate::draw::{Area, Picture};
use crate::letters::{Letters, MOST};

/// What one program may use. A drawing with two million lines takes 3 GB at a
/// size where it can be read. The processor's time is for all it is asked:
/// when that is over, or the memory full of what it kept, another program goes
/// on.
pub const BOUNDS: Bounds =
    Bounds { memory: 4 << 30, processor: Duration::from_secs(600), time: TIME };

/// Longer than this nobody waits for a page, and the program is ended.
pub const TIME: Duration = Duration::from_secs(20);

/// The longest a sentence is, in characters.
const SENTENCE: usize = 400;

/// No sheet of paper is larger, in points.
const PAPER: f32 = 1e5;

pub(super) const DAMAGED: &str = "This PDF can't be read.";
const UNREAD: &str = "The file can't be read.";

/// The size of a page as it is looked at, in points, 72 to the inch.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Page {
    pub width: f32,
    pub height: f32,
}

/// Why there is no document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// It has a password, and this wasn't it.
    Locked,
    /// For the person.
    Sentence(String),
}

/// Why there is no page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Undone {
    /// Nobody waited for it any more.
    Stopped,
    /// For the person.
    Sentence(String),
}

/// Opens documents, each in a process of its own. Made once, with the app's
/// processes and the place of its `overterm-page`.
#[derive(Debug, Clone)]
pub struct Reader {
    program: Program,
    bounds: Bounds,
}

impl Reader {
    /// `program` is one whose `main` is [`super::run`], by its full path.
    pub fn new(processes: Processes, program: impl Into<PathBuf>) -> Self {
        Self { program: Program::new(processes, program), bounds: BOUNDS }
    }

    /// Of the process, in place of the usual ones; their time is each
    /// question's.
    #[must_use]
    pub fn bounds(mut self, bounds: Bounds) -> Self {
        self.bounds = bounds;
        self
    }

    /// The document in `path`; `password` is empty for one that has none. It
    /// takes the calling thread, as all that the document is asked does, so
    /// never the interface's.
    pub fn open(
        &self,
        path: &Path,
        password: &Password,
        cancel: &Cancel,
    ) -> Result<Document, Refused> {
        let mut document = Document {
            reader: self.clone(),
            path: path.to_owned(),
            password: password.clone(),
            version: Version::of(path).map_err(Refused::Sentence)?,
            pages: Arc::new([]),
            talk: None,
        };
        let (talk, pages) = document.start(cancel)?;
        (document.talk, document.pages) = (Some(talk), pages.into());
        Ok(document)
    }
}

/// One that is looked at. It is asked for one thing after the other, from one
/// thread. The program behind it ends with it.
#[derive(Debug)]
pub struct Document {
    reader: Reader,
    path: PathBuf,
    password: Password,
    version: Version,
    pages: Arc<[Page]>,
    /// None while nothing is wanted of it.
    talk: Option<Talk>,
}

#[derive(Debug)]
struct Talk {
    started: Started,
    fonts: Installed,
    /// It has answered already: if it can't any more, a new one may.
    was_used: bool,
}

/// Which file it is: another one may have its name by now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Version {
    bytes: u64,
    modified: Option<SystemTime>,
}

impl Version {
    fn of(path: &Path) -> Result<Self, String> {
        // Asked first: opening a pipe waits for somebody to write in it.
        let about = std::fs::metadata(path).map_err(|_| UNREAD.to_owned())?;
        if !about.is_file() {
            return Err("Not a regular file.".to_owned());
        }
        if about.len() > FILE {
            return Err(format!("Too large to preview here ({}).", size(about.len())));
        }
        Ok(Self { bytes: about.len(), modified: about.modified().ok() })
    }
}

impl Document {
    pub fn pages(&self) -> &Arc<[Page]> {
        &self.pages
    }

    /// The file's length.
    pub fn bytes(&self) -> u64 {
        self.version.bytes
    }

    pub fn draw(&mut self, area: &Area, cancel: &Cancel) -> Result<Picture, Undone> {
        if !area.is_sound() || area.page as usize >= self.pages.len() {
            return Err(Undone::Sentence(sentence(Ended::Failed).to_owned()));
        }
        let (width, height) = (area.width as usize, area.height as usize);
        self.ask(Question::Draw(*area), said::PICTURE, cancel, |output| {
            let mut bgra = vec![0; width * height * 4];
            output.fill(&mut bgra)?;
            Ok(Picture { width, height, bgra })
        })
    }

    pub fn read(&mut self, page: usize, cancel: &Cancel) -> Result<Letters, Undone> {
        let Some(number) = u32::try_from(page).ok().filter(|_| page < self.pages.len()) else {
            return Err(Undone::Sentence(sentence(Ended::Failed).to_owned()));
        };
        self.ask(Question::Read(number), said::LETTERS, cancel, |output| {
            // Four bytes a letter at most, and as many again for the spaces
            // that aren't in the file.
            let mut text = vec![0; output.count(MOST * 8)?];
            output.fill(&mut text)?;
            let text = String::from_utf8(text).map_err(|_| Lost)?;
            let count = output.count(MOST * 2)?;
            sound(count == text.chars().count())?;
            Ok(Letters { text, places: output.list(count)? })
        })
    }

    /// Nobody asks for a while: the program ends, and the next question starts
    /// another one.
    pub fn rest(&mut self) {
        self.talk = None;
    }

    fn ask<T>(
        &mut self,
        question: Question,
        answered: u32,
        cancel: &Cancel,
        mut read: impl FnMut(&mut In) -> Result<T, Lost>,
    ) -> Result<T, Undone> {
        loop {
            if cancel.is_cancelled() {
                return Err(Undone::Stopped);
            }
            let mut talk = match self.talk.take() {
                Some(talk) => talk,
                None => match self.start(cancel) {
                    Ok((talk, _)) => talk,
                    Err(_) if cancel.is_cancelled() => return Err(Undone::Stopped),
                    Err(Refused::Sentence(why)) => return Err(Undone::Sentence(why)),
                    Err(Refused::Locked) => return Err(Undone::Sentence(DAMAGED.to_owned())),
                },
            };
            let Talk { started, fonts, was_used } = &mut talk;
            let answer = started.turn(self.reader.bounds.time, cancel, |input, output, clock| {
                question.write(input)?;
                loop {
                    let mut from = In::new(output);
                    match from.number()? {
                        said::FONT => fonts.answer(&mut from, input, clock)?,
                        said::TOO_MUCH => return Ok(None),
                        what if what == answered => return Ok(Some(read(&mut from)?)),
                        _ => return Err(Lost),
                    }
                }
            });
            // One that has done much may have no time or room left for more.
            let is_worn = std::mem::replace(was_used, true);
            return Err(match answer {
                Ok(Some(answer)) => {
                    self.talk = Some(talk);
                    return Ok(answer);
                }
                Ok(None) | Err(Ended::Overworked | Ended::Failed) if is_worn => continue,
                Err(Ended::Stopped) => Undone::Stopped,
                Err(ended) => Undone::Sentence(sentence(ended).to_owned()),
                Ok(None) => Undone::Sentence(format!(
                    "This page needs more than {} of memory to be drawn.",
                    size(self.reader.bounds.memory)
                )),
            });
        }
    }

    /// The file to a new program, and the pages back.
    fn start(&self, cancel: &Cancel) -> Result<(Talk, Vec<Page>), Refused> {
        let bounds = &self.reader.bounds;
        let refused = |ended| Refused::Sentence(obituary(ended).to_owned());
        if Version::of(&self.path) != Ok(self.version) {
            return Err(Refused::Sentence("The file has changed.".to_owned()));
        }
        let file = File::open(&self.path).map_err(|_| Refused::Sentence(UNREAD.to_owned()))?;
        let mut file = file.take(FILE + 1);
        let request = Request { room: Room::from(bounds), password: self.password.clone() };
        let mut started = self.reader.program.start(bounds).map_err(refused)?;
        let mut is_unread = false;
        let pages = started.turn(bounds.time, cancel, |input, output, _| {
            match request.write(input).and_then(|()| send(&mut file, input)) {
                Err(error) if error.kind() == io::ErrorKind::Other => {
                    is_unread = true;
                    return Err(Lost);
                }
                // One that has had enough of a file stops listening to it: what
                // it says then is heard all the same.
                Err(error) if error.kind() != io::ErrorKind::BrokenPipe => return Err(Lost),
                _ => {}
            }
            opened(output, bounds)
        });
        let pages = match pages {
            _ if is_unread => return Err(Refused::Sentence(UNREAD.to_owned())),
            Ok(pages) => pages?,
            Err(ended) => return Err(refused(ended)),
        };
        if !self.pages.is_empty() && self.pages.len() != pages.len() {
            return Err(refused(Ended::Failed));
        }
        Ok((Talk { started, fonts: Installed::default(), was_used: false }, pages))
    }
}

/// An error inside `Ok` is the program's own answer.
fn opened(output: &mut PipeReader, bounds: &Bounds) -> Result<Result<Vec<Page>, Refused>, Lost> {
    let mut output = In::new(output);
    Ok(match output.number()? {
        said::OPEN => {
            let count = output.count(PAGES)?;
            sound(count > 0)?;
            let side = |side: f32| if side.is_finite() { side.clamp(1.0, PAPER) } else { 1.0 };
            let pages = output.list::<u32, 2>(count)?.into_iter().map(|size| {
                let [width, height] = size.map(|bits| side(f32::from_bits(bits)));
                Page { width, height }
            });
            Ok(pages.collect())
        }
        said::LOCKED => Err(Refused::Locked),
        said::ERROR => Err(Refused::Sentence(plain(&output.text()?, SENTENCE))),
        said::TOO_MUCH => Err(Refused::Sentence(format!(
            "This file needs more than {} of memory to show, so it wasn't read.",
            size(bounds.memory)
        ))),
        _ => return Err(Lost),
    })
}

/// Of the document.
fn obituary(ended: Ended) -> &'static str {
    match ended {
        Ended::Missing => "This build of Overterm has no PDF reader.",
        Ended::Unstarted => "The PDF reader couldn't be started.",
        Ended::Stopped => "Reading this file was stopped.",
        Ended::Late | Ended::Overworked => "Reading this PDF took too long, so it was stopped.",
        Ended::Failed => DAMAGED,
    }
}

/// Of a page.
fn sentence(ended: Ended) -> &'static str {
    match ended {
        Ended::Late | Ended::Overworked => "This page takes too long to draw.",
        Ended::Failed => "This page can't be drawn.",
        other => obituary(other),
    }
}
