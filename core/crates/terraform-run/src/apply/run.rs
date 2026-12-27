//! An apply on its way, whether this app has started it or one before it.
//!
//! Both follow it alike: the file that it writes to is read as it grows, until nothing of it
//! runs any more. Then the launcher has written down terraform's exit code, and that says how
//! it ended. **Without one it is not known**: never that it went well, and never that it
//! failed. What terraform says may be cut short by a full disk, and decides nothing.
//!
//! **Nothing here kills an apply.** It hears one interrupt when a person says so, and a
//! second when they have been told what that does. That it was interrupted is written down
//! before it is, for the app that comes after this one: its first would be the second.

use std::collections::BTreeSet;
use std::fmt;
use std::fs::File;
use std::io::{self, BufRead as _, BufReader, Read as _, Seek as _, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock, PoisonError, mpsc};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use futures::FutureExt as _;
use overterm_platform::process::{
    Began, Detached, Exit, Held, Outcome, ProcessError, ProcessId, Processes, Signal,
};
use overterm_platform::this_boot;
use overterm_terraform::closing::Ours;
use overterm_terraform::hidden::Hidden;
use overterm_terraform::lock::Lock;
use overterm_terraform::said::escaped;
use overterm_terraform::stream::{Counts, HELD_BACK, Lines};

use super::NotApplied;
use super::kept::{Kept, Life, Marker, PROVIDERS};
use super::progress::Progress;
use crate::heard::{Board, Ears, Told, Written};
use crate::run::{Runs, first_error};
use crate::session::{Place, Session, Shown, Watched};
use crate::turns::{Does, Place as Turn, Shared, Who};

/// How often its file is looked at.
const PAUSE: Duration = Duration::from_millis(100);
/// How often what runs is, once its launcher is gone.
const SLOW: Duration = Duration::from_millis(500);
/// How often another app is looked for that has applies, while there is one.
const OTHERS: Duration = Duration::from_secs(2);
/// Within so long its launcher has started terraform, or something is wrong with it.
const BEGINS: Duration = Duration::from_secs(5);
/// Of its errors only the end is read.
const ERRORS: u64 = 16 << 10;
/// So many lines are read again of what was held back, each no longer than this.
const LINES: usize = 5_000;
const LONGEST_LINE: u64 = 1 << 20;
/// Terraform writes this one in the folder it runs in, when it can't save a state.
const ERRORED: &str = "errored.tfstate";

/// Clones are the same one. It is followed on a thread of its own, whoever has it.
#[derive(Clone)]
pub struct ApplyRun(Arc<Inner>);

struct Inner {
    id: String,
    session: Session,
    processes: Processes,
    place: Place,
    state: Shared,
    marker: Marker,
    is_found: bool,
    launcher: ProcessId,
    /// Only where this app has started it.
    own: OnceLock<Detached>,
    kept: Kept,
    was_stopped: AtomicBool,
    was_cut_off: AtomicBool,
    now: Watched<ApplyNow>,
}

#[derive(Clone, Debug)]
pub struct ApplyNow {
    pub progress: Progress,
    /// `None` while it runs.
    pub end: Option<ApplyEnd>,
}

#[derive(Clone, Debug)]
pub struct ApplyEnd {
    pub how: ApplyHow,
    /// What terraform says it did; `None` where that part isn't there.
    pub counts: Option<Counts>,
    /// Who had the state's lock, where that was in the way.
    pub lock: Option<Lock>,
    /// The state isn't where it belongs. Nothing else is to be planned or applied before it
    /// is.
    pub unsaved: Option<Unsaved>,
    /// What it had started and left running, by name: a tunnel, a server. Nobody ends it.
    pub still_running: Vec<String>,
    /// What the person has to know of what it left.
    pub left_behind: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApplyHow {
    Applied,
    /// With the first of its errors.
    Failed(String),
    /// It was asked to, and has ended in its own time.
    Stopped,
    /// Terraform never ran, or was stopped before it did anything.
    NeverBegan(String),
    NotKnown(Unsaid),
}

/// Why nobody knows how it ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unsaid {
    /// The computer was started again meanwhile.
    Restarted,
    /// Somebody has killed terraform, or the system has.
    Killed,
    /// It ended with a code that terraform hasn't got for an apply: it has crashed.
    Crashed(i32),
    /// Its launcher was killed, or the disk had no room for a line.
    NotWrittenDown,
}

/// Where a state is that terraform couldn't save. It has every secret of the state's in the
/// clear.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unsaved {
    /// In `errored.tfstate`, in the root's folder.
    File(PathBuf),
    /// Terraform couldn't write even that. The state stands in what it has said, and that is
    /// kept here until the person has [saved it](ApplyRun::state_was_saved).
    Said(PathBuf),
    /// Nowhere.
    Lost,
}

/// What became of a person's Stop.
#[derive(Debug)]
pub enum Stop {
    /// It was asked to end, and does so in its own time.
    Asked,
    /// It was before, by this app or the one before it. Another interrupt is
    /// [`cut_off`](ApplyRun::cut_off).
    WasAsked,
    Over,
    /// Nobody heard it: on Windows only the logon it was started in can ask it. Then it is
    /// as though nobody had pressed.
    NotHeard(Option<io::Error>),
}

impl Unsaved {
    /// What terraform has left in the root's `folder`.
    pub(super) fn in_folder(folder: &Path) -> Option<Self> {
        let file = folder.join(ERRORED);
        file.symlink_metadata().is_ok().then_some(Self::File(file))
    }

    /// What to do about it. The ways are terraform's own.
    pub fn way(&self, tool: &str) -> String {
        let tool = escaped(tool);
        match self {
            Self::File(_) => format!(
                "Terraform couldn't save the state. It is in {ERRORED}, in the root's folder, \
                 and nowhere else. Run “{tool} state push {ERRORED}” there and delete the file: \
                 another plan or apply before that forks the state. Every secret of the state is \
                 in the file."
            ),
            Self::Said(path) => format!(
                "Terraform couldn't save the state, nor write it to a file. It stands in what \
                 terraform has said, and nowhere else: in {}, on the line with “Emergency state \
                 dump”. Save what is under “state” there, from the first {{ to the last }}, as \
                 {ERRORED} in the root's folder, and run “{tool} state push {ERRORED}”. Another \
                 plan or apply before that forks the state. Every secret of the state is in it.",
                path.display()
            ),
            Self::Lost => "Terraform couldn't save the state anywhere. What it has made is there \
                           and in no state: it has to be imported, one by one."
                .to_owned(),
        }
    }
}

impl ApplyRun {
    /// Lets `held` go, which is written down by now, and follows it.
    pub(super) fn begin(
        session: &Session,
        runs: &Runs,
        kept: &Kept,
        marker: Marker,
        shown: &Shown,
        held: Held,
        turn: Turn,
    ) -> Result<Self, NotApplied> {
        let progress = Progress::of(Some(&shown.plan));
        let run = Self::of(session, runs, kept, marker, held.id(), progress, false);
        // Before it is let go: nothing runs that nobody follows.
        let (go, let_go) = mpsc::channel::<()>();
        let (own, hidden) = (run.clone(), shown.hidden.clone());
        let follow = move || {
            if let_go.recv().is_ok() {
                own.follow(Some(&hidden), turn);
            }
        };
        let thread = thread::Builder::new().name("terraform apply".to_owned()).spawn(follow);
        thread.map_err(NotApplied::Kept)?;
        let detached = held.release().map_err(NotApplied::Start)?;
        let _ = run.0.own.set(detached);
        session.all().applies.push(run.clone());
        let _ = go.send(());
        Ok(run)
    }

    fn of(
        session: &Session,
        runs: &Runs,
        kept: &Kept,
        marker: Marker,
        launcher: ProcessId,
        progress: Progress,
        is_found: bool,
    ) -> Self {
        let place = Place {
            checkout: marker.checkout.clone(),
            root: marker.root.clone(),
            workspace: marker.workspace.clone(),
        };
        let own = || Shared::Folder(crate::long::real(marker.folder.clone()));
        Self(Arc::new(Inner {
            id: session.new_id("ap"),
            session: session.clone(),
            processes: runs.processes.clone(),
            place,
            state: marker.identity().map_or_else(own, Shared::State),
            marker,
            is_found,
            launcher,
            own: OnceLock::new(),
            was_stopped: AtomicBool::new(kept.was_interrupted(false)),
            was_cut_off: AtomicBool::new(kept.was_interrupted(true)),
            kept: kept.clone(),
            now: Watched::new(ApplyNow { progress, end: None }),
        }))
    }

    pub fn id(&self) -> &str {
        &self.0.id
    }

    pub fn place(&self) -> &Place {
        &self.0.place
    }

    pub fn began(&self) -> SystemTime {
        self.0.marker.began()
    }

    /// As the person had marked it then.
    pub fn is_production(&self) -> bool {
        self.0.marker.is_production
    }

    /// Whether an earlier run of the app has started it. Then its plan is gone, and with it
    /// what is marked as sensitive: what may have a value in it isn't shown
    /// ([`all_it_said`](Self::all_it_said)).
    pub fn is_found(&self) -> bool {
        self.0.is_found
    }

    pub fn now(&self) -> ApplyNow {
        self.0.now.lock().clone()
    }

    /// The same without a copy, for who draws it. It isn't kept for long.
    pub fn read<T>(&self, read: impl FnOnce(&ApplyNow) -> T) -> T {
        read(&self.0.now.lock())
    }

    /// How it ended, or how far it is after `most`.
    pub fn wait(&self, most: Duration) -> ApplyNow {
        self.0.now.wait(most, |now| now.end.is_some())
    }

    pub fn is_over(&self) -> bool {
        self.read(|now| now.end.is_some())
    }

    pub(crate) fn ours(&self) -> Ours {
        Ours {
            root: self.0.place.name().to_owned(),
            age: self.began().elapsed().unwrap_or_default(),
            outlives_the_app: self.0.marker.outlives_the_app,
        }
    }

    /// Whether the only copy of its state is in what it has said.
    fn holds_the_state(&self) -> bool {
        self.read(|now| {
            let unsaved = now.end.as_ref().and_then(|end| end.unsaved.as_ref());
            matches!(unsaved, Some(Unsaved::Said(_)))
        })
    }

    pub(super) fn unsaved_at(&self, state: &Shared) -> Option<Unsaved> {
        let is_it = self.0.state == *state && self.holds_the_state();
        is_it.then(|| self.read(|now| now.end.as_ref()?.unsaved.clone())).flatten()
    }

    /// The person has read how it ended, so nothing of it is kept any more. Until then each
    /// run of the app tells them. Nothing happens while it runs, and while the only copy of
    /// a state is in it: that is for [`state_was_saved`](Self::state_was_saved).
    pub fn seen(&self) {
        if self.is_over() && !self.holds_the_state() {
            self.let_go();
        }
    }

    /// The person says that they have saved the state that [`Unsaved::Said`] is. What it is
    /// in is deleted.
    pub fn state_was_saved(&self) {
        if self.is_over() {
            self.let_go();
        }
    }

    fn let_go(&self) {
        self.0.kept.remove();
        let mut all = self.0.session.all();
        all.applies.retain(|run| !Arc::ptr_eq(&run.0, &self.0));
        all.followed.remove(self.0.kept.name());
    }

    // Stopped

    /// Asks terraform to end, as Ctrl-C does: it waits for what it is at, writes the state
    /// and gives its lock back, however long that takes. In its first moments this waits
    /// until terraform is there to hear it, some seconds at most, so it isn't for the
    /// interface's thread.
    pub fn stop(&self) -> Stop {
        if self.is_over() {
            return Stop::Over;
        }
        // On a full disk it is remembered here alone.
        let is_first = self.0.kept.note_interrupt(false).unwrap_or(true);
        if self.0.was_stopped.swap(true, Ordering::AcqRel) || !is_first {
            return Stop::WasAsked;
        }
        let stop = self.interrupt();
        if matches!(stop, Stop::NotHeard(_)) {
            self.0.was_stopped.store(false, Ordering::Release);
            self.0.kept.forget_interrupt(false);
        }
        stop
    }

    /// Whether it was asked to stop, by whichever app.
    pub fn was_stopped(&self) -> bool {
        self.0.was_stopped.load(Ordering::Acquire)
    }

    /// What a person is told before they [cut it off](Self::cut_off).
    pub const IF_CUT_OFF: &str = "Interrupted a second time, terraform gives up at once: what it \
                                  is making may be there and in no state, and the state may stay \
                                  locked in your name.";

    /// The second interrupt, for a person who has read [`IF_CUT_OFF`](Self::IF_CUT_OFF).
    /// `None` where it wasn't asked to stop: this would be the first.
    pub fn cut_off(&self) -> Option<Stop> {
        if !self.was_stopped() {
            return None;
        }
        if self.is_over() {
            return Some(Stop::Over);
        }
        let _ = self.0.kept.note_interrupt(true);
        let was_before = self.0.was_cut_off.swap(true, Ordering::AcqRel);
        let stop = self.interrupt();
        if matches!(stop, Stop::NotHeard(_)) && !was_before {
            self.0.was_cut_off.store(false, Ordering::Release);
            self.0.kept.forget_interrupt(true);
        }
        Some(stop)
    }

    fn interrupt(&self) -> Stop {
        if !self.can_hear() {
            return Stop::NotHeard(None);
        }
        let sent = match self.0.own.get().filter(|own| own.exit().is_none()) {
            Some(own) => own.signal(Signal::Interrupt).map(|()| true),
            None => self.0.processes.signal_session(&self.0.launcher, Signal::Interrupt),
        };
        match sent {
            Ok(true) => Stop::Asked,
            Ok(false) => Stop::NotHeard(None),
            Err(error) => Stop::NotHeard(Some(error)),
        }
    }

    /// Waits until terraform is there: one that is sent while its launcher starts it is
    /// lost.
    fn can_hear(&self) -> bool {
        let deadline = Instant::now() + BEGINS;
        loop {
            let began = Began::read(&self.0.kept.outcome());
            match began {
                Ok(Began::As(_)) => return true,
                // It couldn't be written down any further, or read, and has begun by now.
                _ if Instant::now() > deadline => return !matches!(began, Ok(Began::No)),
                _ if !self.launcher_runs() => return false,
                _ => thread::sleep(Duration::from_millis(10)),
            }
        }
    }

    // Followed

    fn follow(&self, hidden: Option<&Hidden>, turn: Turn) {
        let board = Board::default();
        let mut ears = match hidden {
            Some(hidden) => Ears::new(&board, hidden, turn),
            None => Ears::holding_back(&board, turn),
        };
        let mut file = File::open(self.0.kept.out()).ok();
        let mut buffer = vec![0; 64 << 10];
        let mut is_over = false;
        loop {
            match file.as_mut().map_or(Ok(0), |file| file.read(&mut buffer)) {
                Ok(0) => {}
                Ok(count) => {
                    ears.hear(&buffer[..count]);
                    self.tell(&board);
                    continue;
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                // It can't be read any more, and terraform goes on.
                Err(_) => file = None,
            }
            // What it wrote last was read after it had ended.
            if is_over {
                break;
            }
            match self.0.kept.life(&self.0.launcher, self.launcher_runs()) {
                Life::Launched => self.pause(),
                Life::Alone => thread::sleep(SLOW),
                Life::Over => is_over = true,
            }
        }
        // Whoever hears of the end may delete it.
        drop(file);
        // Providers of a terraform that is gone, whose launcher was killed: nobody ends them
        // any more.
        self.0.launcher.kill_helpers(PROVIDERS);
        // Before the state is free: whoever gets the turn next is to know of it.
        self.0.session.wrote(&self.0.place, Some(self.0.state.clone()));
        drop(ears);
        self.tell(&board);
        let end = self.end(&board.told(), hidden);
        self.0.now.change(|now| now.end = Some(end));
    }

    fn tell(&self, board: &Board) {
        while let Some(Some(heard)) = board.next().now_or_never() {
            self.0.now.change(|now| {
                heard.messages.iter().for_each(|message| now.progress.hear(message));
            });
        }
        // Lines of which nothing is shown bring no message.
        let held_back = board.held_back();
        self.0.now.change(|now| now.progress.held_back = held_back);
    }

    fn launcher_runs(&self) -> bool {
        match self.0.own.get() {
            Some(own) => own.exit().is_none(),
            None => self.0.launcher.is_running(),
        }
    }

    fn pause(&self) {
        match self.0.own.get() {
            Some(own) => _ = own.wait_for(PAUSE),
            None => thread::sleep(PAUSE),
        }
    }

    /// How terraform ended, as its launcher wrote it down. On a full disk it couldn't, and
    /// an app that is its parent sees the code that it ended with itself. Not on Windows:
    /// what is killed there ends with whatever code its killer likes.
    fn outcome(&self) -> Option<Outcome> {
        if let Ok(Some(outcome)) = Outcome::read(&self.0.kept.outcome()) {
            return Some(outcome);
        }
        match self.0.own.get()?.exit()? {
            Exit::Code(code @ 0..=1) if cfg!(unix) => Some(Outcome::Ended(Exit::Code(code))),
            _ => None,
        }
    }

    fn end(&self, told: &Told, hidden: Option<&Hidden>) -> ApplyEnd {
        /// What an interrupt ends a program with that doesn't hear them yet: a signal, or on
        /// Windows a code (`STATUS_CONTROL_C_EXIT`).
        const INTERRUPTED: Exit = match cfg!(windows) {
            true => Exit::Code(0xC000_013A_u32.cast_signed()),
            false => Exit::Signal(2),
        };
        let kept = &self.0.kept;
        // A launcher that was killed leaves it.
        let _ = kept.plan_is_in_use();
        let stopped_early = || "it was stopped before it had begun".to_owned();
        let how = match self.outcome() {
            Some(Outcome::Ended(Exit::Code(0))) => ApplyHow::Applied,
            Some(Outcome::Ended(Exit::Code(1))) if self.was_stopped() => ApplyHow::Stopped,
            Some(Outcome::Ended(Exit::Code(1))) => ApplyHow::Failed(self.why(told, hidden)),
            // Terraform hears interrupts from its first moments on, before it looks at
            // anything. One that ends it came before those.
            Some(Outcome::Ended(INTERRUPTED)) if self.was_stopped() => {
                ApplyHow::NeverBegan(stopped_early())
            }
            Some(Outcome::Ended(Exit::Code(code))) => ApplyHow::NotKnown(Unsaid::Crashed(code)),
            Some(Outcome::Ended(Exit::Signal(_) | Exit::Unknown)) => {
                ApplyHow::NotKnown(Unsaid::Killed)
            }
            Some(Outcome::NotStarted(error)) => {
                ApplyHow::NeverBegan(io::Error::from_raw_os_error(error).to_string())
            }
            Some(Outcome::Interrupted) => ApplyHow::NeverBegan(stopped_early()),
            None if matches!(Began::read(&kept.outcome()), Ok(Began::No)) => {
                ApplyHow::NeverBegan("Overterm ended before it had started terraform".to_owned())
            }
            None => {
                let boots = self.0.marker.boot.as_ref().zip(this_boot());
                ApplyHow::NotKnown(match boots {
                    Some((then, now)) if *then != now => Unsaid::Restarted,
                    _ => Unsaid::NotWrittenDown,
                })
            }
        };
        let counts = self.read(|now| now.progress.counts.clone());
        let unsaved = Unsaved::in_folder(&self.0.marker.folder).or(match told.unsaved {
            // Where it can't be put aside it is where it was.
            Some(Written::InWords) => {
                Some(Unsaved::Said(kept.put_aside().unwrap_or_else(|_| kept.out())))
            }
            Some(Written::Nowhere) => Some(Unsaved::Lost),
            Some(Written::InAFile) | None => None,
        });
        let left = Outcome::left(&kept.outcome()).unwrap_or_default();
        let still_running: Vec<String> = left.iter().filter_map(name).collect();
        let was_cut_off = self.0.was_cut_off.load(Ordering::Acquire);
        let mut said: Vec<String> = Vec::new();
        said.extend(how.leaves(counts.is_some(), was_cut_off));
        said.extend(match &unsaved {
            Some(unsaved) => Some(unsaved.way(&self.0.marker.tool)),
            None => how.wants_another_plan(was_cut_off).then(|| AGAIN.to_owned()),
        });
        if !still_running.is_empty() {
            said.push(format!("It has left running: {}.", still_running.join(", ")));
        }
        let left_behind = (!said.is_empty()).then(|| said.join(" "));
        ApplyEnd { how, counts, lock: told.lock.clone(), unsaved, still_running, left_behind }
    }

    /// The first of terraform's own words for it.
    fn why(&self, told: &Told, hidden: Option<&Hidden>) -> String {
        let said = told.errors().next().map(|error| error.summary.clone());
        match said.or_else(|| last_error(&self.0.kept.errors(), hidden?)) {
            Some(said) if said == HELD_BACK => format!("terraform says why {HELD_BACK}"),
            Some(said) => said,
            None => "terraform apply ended with 1".to_owned(),
        }
    }

    /// What a person is told before they see [all that it said](Self::all_it_said).
    pub const IF_SHOWN: &str = "Overterm has lost which values are secret, as the plan went with \
                                the app that made it. Passwords and keys may stand in this log in \
                                the clear.";

    /// All that it has said, read once more, with nothing masked but what looks like a
    /// secret: for an apply that was [found](Self::is_found), once a person who has read
    /// [`IF_SHOWN`](Self::IF_SHOWN) presses for it. **For nobody else**: no agent has it, and
    /// it goes into no log and onto no clipboard by itself.
    pub fn all_it_said(&self) -> io::Result<Vec<String>> {
        let mut file = BufReader::new(File::open(self.0.kept.out())?);
        let lines = Lines::new(&Hidden::default());
        let mut said = Vec::new();
        let mut line = Vec::new();
        while said.len() < LINES {
            line.clear();
            if file.by_ref().take(LONGEST_LINE + 2).read_until(b'\n', &mut line)? == 0 {
                break;
            }
            if !line.trim_ascii().is_empty() {
                said.push(lines.read(&line).said().into_owned());
            }
        }
        Ok(said)
    }
}

const AGAIN: &str = "Plan it again: if the state is still locked, terraform names the lock, and \
                     you can look at it there.";

impl ApplyHow {
    fn leaves(&self, has_counts: bool, was_cut_off: bool) -> Option<String> {
        let said = match self {
            Self::NeverBegan(_) | Self::Failed(_) => return None,
            Self::Applied if has_counts => return None,
            Self::Applied => {
                "It went well. What it did isn't in what it has said, which ends before that."
            }
            Self::Stopped if was_cut_off => {
                "It was cut off: what it was making may be there and in no state, and the state \
                 may be locked in your name."
            }
            Self::Stopped => {
                "It has ended early. What it had done stays done, and what it was at may be \
                 marked as tainted: plan again to see what is left."
            }
            Self::NotKnown(why) => {
                let why = match why {
                    Unsaid::Restarted => {
                        "It was cut off when the computer was started again.".to_owned()
                    }
                    Unsaid::Killed => "Terraform was killed.".to_owned(),
                    Unsaid::Crashed(code) => {
                        format!("Terraform has crashed: it ended with {code}.")
                    }
                    Unsaid::NotWrittenDown => "It has ended, and nobody wrote down how.".to_owned(),
                };
                return Some(format!(
                    "{why} What it was making may be there and in no state, and the state may \
                     still be locked."
                ));
            }
        };
        Some(said.to_owned())
    }

    fn wants_another_plan(&self, was_cut_off: bool) -> bool {
        matches!(self, Self::NotKnown(_)) || (*self == Self::Stopped && was_cut_off)
    }
}

/// `cloudflared (process 4242)`, where it still runs.
fn name(process: &ProcessId) -> Option<String> {
    let program = process.program()?;
    let name = program.file_name()?.to_string_lossy().into_owned();
    Some(format!("{} (process {})", escaped(&name), process.pid()))
}

/// What it has said beside its stream: that it doesn't know a flag, or a version manager's
/// words.
fn last_error(path: &Path, hidden: &Hidden) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let start = file.metadata().ok()?.len().saturating_sub(ERRORS);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut said = Vec::new();
    file.take(ERRORS).read_to_end(&mut said).ok()?;
    let said = String::from_utf8_lossy(&said);
    // What it begins in the middle of may be the end of a value, which nobody knows by
    // that.
    let whole = if start == 0 { &*said } else { said.split_once('\n')?.1 };
    first_error(&hidden.by_line().redact(whole)).1
}

/// Told of each apply that is found.
pub(crate) type OnFound = Arc<dyn Fn(ApplyRun) + Send + Sync>;

impl Session {
    /// Looks for the applies that another run of the app has started and whose end nobody has
    /// seen, and follows them from now on. `on_found` is told of each, on some thread: now,
    /// and also later, for an Overterm that still runs keeps its own until it ends. For the
    /// app's start, on a thread of its own. A plan and an apply look again by themselves.
    pub fn find_applies(
        &self,
        runs: &Runs,
        on_found: impl Fn(ApplyRun) + Send + Sync + 'static,
    ) -> io::Result<()> {
        self.all().on_found = Some(Arc::new(on_found));
        self.find_again(runs)
    }

    pub(crate) fn find_again(&self, runs: &Runs) -> io::Result<()> {
        self.take_over(runs)?;
        let others = Kept::going(&runs.folders, None)?;
        let mut all = self.all();
        if !others.has_another_app || std::mem::replace(&mut all.is_waiting, true) {
            return Ok(());
        }
        drop(all);
        // Until none of theirs is left that could become ours.
        let (session, runs) = (self.clone(), runs.clone());
        let wait = move || {
            while Kept::going(&runs.folders, None).is_ok_and(|others| others.has_another_app) {
                thread::sleep(OTHERS);
                let _ = session.take_over(&runs);
            }
            session.all().is_waiting = false;
        };
        let thread = thread::Builder::new().name("terraform applies".to_owned()).spawn(wait);
        if thread.is_err() {
            self.all().is_waiting = false;
        }
        thread.map(|_| ())
    }

    fn take_over(&self, runs: &Runs) -> io::Result<()> {
        // One after the other: two would both follow what they find.
        let _alone = self.finding().lock().unwrap_or_else(PoisonError::into_inner);
        let followed = self.all().followed.clone();
        for (kept, marker) in Kept::take_over(&runs.folders, &followed)? {
            let Ok(launcher) = marker.launcher.parse() else { continue };
            let folder = marker.folder.clone();
            let progress = Progress::of(None);
            let run = ApplyRun::of(self, runs, &kept, marker, launcher, progress, true);
            let who = Who { does: Does::Apply, folder };
            // Whoever plans that state from now on waits for it.
            let turn = runs.turns.line_up(vec![run.0.state.clone()], who);
            let own = run.clone();
            let thread = thread::Builder::new().name("terraform apply".to_owned());
            // One without a thread is found the next time.
            if thread.spawn(move || own.follow(None, turn)).is_err() {
                continue;
            }
            let on_found = {
                let mut all = self.all();
                all.followed.insert(kept.name().to_owned());
                all.applies.push(run.clone());
                all.on_found.clone()
            };
            if let Some(on_found) = on_found {
                on_found(run);
            }
        }
        Ok(())
    }
}

/// Of applies that are written down, those whose state is `marker`'s, by where they are.
pub(super) fn beside(others: &[Marker], marker: &Marker) -> Option<String> {
    let same = others.iter().filter(|other| other.is_at_the_state_of(marker));
    let place = |other: &Marker| {
        let checkout = other.checkout.file_name().unwrap_or_default().to_string_lossy();
        match &*other.root {
            "" => checkout.into_owned(),
            root => format!("{root} of {checkout}"),
        }
    };
    let places: BTreeSet<String> = same.map(place).collect();
    (!places.is_empty()).then(|| places.into_iter().collect::<Vec<_>>().join(", "))
}

impl From<ProcessError> for NotApplied {
    fn from(error: ProcessError) -> Self {
        Self::Start(error)
    }
}

impl fmt::Display for ApplyHow {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Applied => out.write_str("applied"),
            Self::Failed(why) => write!(out, "failed: {why}"),
            Self::Stopped => out.write_str("stopped"),
            Self::NeverBegan(why) => write!(out, "it never began: {why}"),
            Self::NotKnown(_) => out.write_str("how it ended isn't known"),
        }
    }
}

impl fmt::Debug for ApplyRun {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        write!(out, "ApplyRun({} of {:?})", self.0.id, self.0.place.root)
    }
}
