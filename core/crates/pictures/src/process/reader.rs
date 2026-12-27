use std::fs::File;
use std::io::{self, PipeReader, PipeWriter, Read};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel, sync_channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use overterm_platform::process::Processes;
use overterm_reader::wire::{self, In, send_bytes, sound};
use overterm_reader::{
    Bounds, Cancel, Child, Clock, Ended, Lost, Program, Room, Started, plain, size,
};
use overterm_typefaces::Installed;

use super::answer::Request;
use super::{said, task};
use crate::bitmap::Bitmap;
use crate::coding::Coding;
use crate::decode::{DAMAGED, FILE, MOVING, SIDE};
use crate::{moving, svg};

/// What the program may use for one picture. The largest that is read takes
/// 2.1 GB when it is turned: 1 GB for the decoder, and as much again.
pub const BOUNDS: Bounds =
    Bounds { memory: 3 << 30, processor: Duration::from_secs(120), time: Duration::from_secs(120) };

/// One that moves is played for as long as somebody looks: no limit but this
/// one, for each moment of it.
const MOMENT: Duration = Duration::from_secs(10);
const FOR_EVER: Duration = Duration::from_secs(365 * 24 * 60 * 60);

/// So many moments wait to be shown. The program has made another.
const AHEAD: usize = 1;

/// The longest a sentence or a note is, in characters.
const SENTENCE: usize = 400;

const UNREAD: &str = "The file can't be read.";

#[derive(Debug, Clone)]
pub struct Decoded {
    /// The first of it, if it moves.
    pub bitmap: Bitmap,
    /// As the file says, turned the way it is shown.
    pub size: (u32, u32),
    pub bytes: u64,
    /// Its file again, to be played.
    pub moves: Option<Moves>,
    pub note: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Moves {
    file: Arc<Vec<u8>>,
    coding: Coding,
}

/// One of those that move, and for how long.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub bitmap: Bitmap,
    pub lasts: Duration,
}

/// Reads pictures in processes of their own, one each. Made once, with the
/// app's processes and the place of its `overterm-picture`. What goes wrong is
/// a sentence for the person, always.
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

    /// Of the process, in place of the usual ones.
    #[must_use]
    pub fn bounds(mut self, bounds: Bounds) -> Self {
        self.bounds = bounds;
        self
    }

    /// The picture in `path`, read as what its first bytes and `extension`
    /// say, or `otherwise`. It takes the calling thread until it is read, so
    /// never the interface's.
    pub fn file(
        &self,
        path: &Path,
        extension: &str,
        otherwise: Coding,
        cancel: &Cancel,
    ) -> Result<Decoded, String> {
        // Several at once would take as many times the memory.
        static ONE: Mutex<()> = Mutex::new(());
        let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
        let unread = |_| UNREAD.to_owned();
        // Asked first: opening a pipe waits for somebody to write in it.
        let about = std::fs::metadata(path).map_err(unread)?;
        if !about.is_file() {
            return Err("Not a regular file.".to_owned());
        }
        let too_large = |bytes| format!("Too large to preview here ({}).", size(bytes));
        if about.len() > FILE {
            return Err(too_large(about.len()));
        }
        let mut bytes = Vec::with_capacity(about.len() as usize);
        let mut file = File::open(path).map_err(unread)?.take(FILE + 1);
        file.read_to_end(&mut bytes).map_err(unread)?;
        if bytes.len() as u64 > FILE {
            return Err(too_large(bytes.len() as u64));
        }
        let coding = Coding::of(extension, &bytes[..bytes.len().min(4096)]).unwrap_or(otherwise);
        self.read(bytes, coding, cancel)
    }

    /// The picture in `bytes`.
    pub fn read(&self, bytes: Vec<u8>, coding: Coding, cancel: &Cancel) -> Result<Decoded, String> {
        if let Some(why) = coding.refused() {
            return Err(why.to_owned());
        }
        let mut bounds = self.bounds.clone();
        if coding == Coding::Svg {
            bounds.time = bounds.time.min(svg::TIME);
        }
        let request = Request { task: task::STILL, coding, room: Room::from(&bounds) };
        let talk = |input, output, clock: &Clock| still(&request, &bytes, input, output, clock);
        let still = self
            .program
            .ask(&bounds, cancel, talk)
            .unwrap_or_else(|ended| Err(obituary(ended, coding)))?;
        Ok(Decoded {
            bitmap: still.bitmap,
            size: still.size,
            bytes: bytes.len() as u64,
            note: still.note,
            moves: still.does_move.then(|| Moves { file: Arc::new(bytes), coding }),
        })
    }

    /// From the first moment on, as often as the file says. `make` makes of
    /// each what is wanted, on the thread that waits for them.
    pub fn play<T: Send + 'static>(
        &self,
        moves: &Moves,
        make: impl FnMut(Frame) -> T + Send + 'static,
    ) -> Playing<T> {
        let (give, frames) = sync_channel(AHEAD);
        let running = Arc::new(Mutex::new(Running::Unstarted));
        let (program, moves, own) = (self.program.clone(), moves.clone(), Arc::clone(&running));
        let bounds = Bounds { processor: FOR_EVER, ..self.bounds.clone() };
        let work = move || {
            let Ok(started) = program.start(&bounds) else { return };
            {
                let mut running = lock(&own);
                if matches!(*running, Running::Over) {
                    return;
                }
                *running = Running::Child(started.child.clone());
            }
            let request =
                Request { task: task::MOVING, coding: moves.coding, room: Room::from(&bounds) };
            let mut make = make;
            // An end is an end: the last moment stays.
            let _ = moments(started, &request, &moves.file, |frame| give.send(make(frame)).is_ok());
            // Here, and not where it is shown: this may wait for its end.
            let over = std::mem::replace(&mut *lock(&own), Running::Over);
            drop(over);
        };
        // Without a thread nothing comes: the first picture stays.
        let _ = std::thread::Builder::new().name("moving picture".to_owned()).spawn(work);
        Playing { frames, running }
    }
}

/// A picture that plays. The program that makes its moments has made two or
/// three that nobody saw yet, and waits; it ends with this.
#[derive(Debug)]
pub struct Playing<T> {
    frames: Receiver<T>,
    running: Arc<Mutex<Running>>,
}

#[derive(Debug)]
enum Running {
    Unstarted,
    Child(Child),
    Over,
}

fn lock(running: &Mutex<Running>) -> std::sync::MutexGuard<'_, Running> {
    running.lock().unwrap_or_else(PoisonError::into_inner)
}

impl<T> Playing<T> {
    /// The next one, if it is made. Disconnected after the last.
    pub fn next(&self) -> Result<T, TryRecvError> {
        self.frames.try_recv()
    }

    /// For who may wait.
    pub fn wait(&self, longest: Duration) -> Result<T, RecvTimeoutError> {
        self.frames.recv_timeout(longest)
    }
}

impl<T> Drop for Playing<T> {
    fn drop(&mut self) {
        let mut running = lock(&self.running);
        match &*running {
            // Its thread hears of it, and does the rest.
            Running::Child(child) => child.end(),
            Running::Unstarted => *running = Running::Over,
            Running::Over => {}
        }
    }
}

struct Still {
    bitmap: Bitmap,
    size: (u32, u32),
    does_move: bool,
    note: Option<String>,
}

/// The file there, and the answer back. An error inside `Ok` is the process's
/// own answer.
fn still(
    request: &Request,
    file: &[u8],
    mut input: PipeWriter,
    mut output: PipeReader,
    clock: &Clock,
) -> Result<Result<Still, String>, Lost> {
    tell(request, file, &mut input)?;
    let mut fonts = Installed::default();
    loop {
        let mut output = In::new(&mut output);
        match output.number()? {
            said::FONT => fonts.answer(&mut output, &mut input, clock)?,
            said::PICTURE => {
                let size = (output.number()?, output.number()?);
                sound(size.0 > 0 && size.1 > 0)?;
                let does_move = output.flag()?;
                let note = plain(&output.text()?, SENTENCE);
                let note = (!note.is_empty()).then_some(note);
                let bitmap = bitmap(&mut output, |width, height| width.max(height) <= SIDE.into())?;
                return Ok(Ok(Still { bitmap, size, does_move, note }));
            }
            said::ERROR => return Ok(Err(plain(&output.text()?, SENTENCE))),
            _ => return Err(Lost),
        }
    }
}

/// Every moment to `show`, until it wants no more.
fn moments(
    started: Started,
    request: &Request,
    file: &[u8],
    mut show: impl FnMut(Frame) -> bool,
) -> Result<(), Lost> {
    let Started { child, mut input, mut output } = started;
    std::thread::scope(|scope| {
        let (waits, waiting) = channel();
        let running = &child;
        let watch = std::thread::Builder::new().name("moving picture's time".to_owned());
        watch.spawn_scoped(scope, move || watch_moments(running, &waiting))?;
        let is_awaited = |waits: &Sender<()>| waits.send(()).map_err(|_| Lost);
        is_awaited(&waits)?;
        tell(request, file, &mut input)?;
        loop {
            let mut output = In::new(&mut output);
            if output.number()? != said::MOMENT {
                return Ok(());
            }
            let lasts = Duration::from_millis(output.long()?).min(moving::LONGEST);
            let is_small = |width: u64, height: u64| width.saturating_mul(height) <= MOVING;
            let bitmap = bitmap(&mut output, is_small)?;
            is_awaited(&waits)?;
            if !show(Frame { bitmap, lasts }) {
                return Ok(());
            }
            is_awaited(&waits)?;
        }
    })
}

/// Told as a moment begins to be waited for, and as it is there: ends the
/// program when that takes too long. The time between two is a person's.
fn watch_moments(child: &Child, waiting: &Receiver<()>) {
    while waiting.recv().is_ok() {
        match waiting.recv_timeout(MOMENT) {
            Ok(()) => {}
            Err(RecvTimeoutError::Timeout) => return child.end(),
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

fn tell(request: &Request, file: &[u8], input: &mut PipeWriter) -> Result<(), Lost> {
    // One that has had enough of a file stops listening to it: what it says
    // then is heard all the same.
    match request.write(input).and_then(|()| send_bytes(file, input)) {
        Err(error) if error.kind() != io::ErrorKind::BrokenPipe => Err(Lost),
        _ => Ok(()),
    }
}

/// The process read a file from anywhere: its word on a size is held against
/// the limits again before there is room for it.
fn bitmap(output: &mut In, is_allowed: impl Fn(u64, u64) -> bool) -> wire::Result<Bitmap> {
    let (width, height) = (output.number()?, output.number()?);
    sound(width > 0 && height > 0 && is_allowed(width.into(), height.into()))?;
    let (width, height) = (width as usize, height as usize);
    let mut rgba = vec![[0; 4]; width * height];
    output.fill(rgba.as_flattened_mut())?;
    Ok(Bitmap::new(width, height, rgba))
}

fn obituary(ended: Ended, coding: Coding) -> String {
    let is_svg = coding == Coding::Svg;
    match ended {
        Ended::Missing => "This build of Overterm has no picture reader.",
        Ended::Unstarted => "The picture reader couldn't be started.",
        Ended::Stopped => "Reading this file was stopped.",
        Ended::Late | Ended::Overworked if is_svg => "This SVG takes too long to draw.",
        Ended::Late | Ended::Overworked => "Reading this image took too long, so it was stopped.",
        Ended::Failed if is_svg => svg::DAMAGED,
        Ended::Failed => DAMAGED,
    }
    .to_owned()
}
