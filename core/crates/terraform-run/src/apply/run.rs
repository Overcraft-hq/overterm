//! An apply on its way, whether this app has started it or one before it.
//!
//! Both follow it alike: the file that it writes to is read as it grows, until nothing of it
//! runs any more. Then the launcher has written down terraform's exit code, and that says how
//! it ended. **Without one it is not known**: never that it went well, and never that it
//! failed. What terraform says may be cut short by a full disk, and decides nothing.
//!
//! **Nothing here kills an apply.** It hears one interrupt when a person says so, and a
//! second when they have been told what that does. That it was asked to stop is written down
//! before it is, for the app that comes after this one: its first would be the second.

use std::fmt;
use std::fs::File;
use std::io::{self, BufRead as _, BufReader, Read as _, Seek as _, SeekFrom};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock, mpsc};
use std::thread;
use std::time::{Duration, SystemTime};

use futures::FutureExt as _;
use overterm_platform::process::{
    Detached, Exit, Held, Outcome, ProcessError, ProcessId, Processes, Signal,
};
use overterm_platform::this_boot;
use overterm_terraform::closing::Ours;
use overterm_terraform::hidden::Hidden;
use overterm_terraform::lock::Lock;
use overterm_terraform::stream::{Counts, Lines};

use super::NotApplied;
use super::kept::{Kept, Marker};
use super::progress::Progress;
use crate::heard::{Board, Ears, Told};
use crate::run::{Runs, first_error};
use crate::session::{Place, Session, Shown, Watched};
use crate::turns::{Does, Place as Turn, Shared, Who};

/// How often its file is looked at.
const PAUSE: Duration = Duration::from_millis(100);
/// And how often what runs is, once its launcher is gone.
const SLOW: Duration = Duration::from_millis(500);
/// Of its errors only the end is read.
const ERRORS: u64 = 16 << 10;
/// So many lines are read again of what was held back, each no longer than this.
const HELD_BACK: usize = 5_000;
const LONGEST_LINE: u64 = 1 << 20;

/// Clones are the same one. It is followed on a thread of its own, whoever has it.
#[derive(Clone)]
pub struct ApplyRun(Arc<Inner>);

struct Inner {
    id: String,
    session: Session,
    processes: Processes,
    place: Place,
    state: Shared,
    began: SystemTime,
    is_production: bool,
    outlives_the_app: bool,
    is_found: bool,
    boot: Option<String>,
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
    /// Terraform never ran.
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
    /// Its launcher was killed, or the disk had no room for a line.
    NotWrittenDown,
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

impl ApplyRun {
    /// Lets `held` go, which is written down by now, and follows it.
    pub(super) fn begin(
        session: &Session,
        runs: &Runs,
        kept: &Kept,
        marker: &Marker,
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
        marker: &Marker,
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
            began: marker.began(),
            is_production: marker.is_production,
            outlives_the_app: marker.outlives_the_app,
            is_found,
            boot: marker.boot.clone(),
            launcher,
            own: OnceLock::new(),
            was_stopped: AtomicBool::new(kept.was_stopped()),
            was_cut_off: AtomicBool::new(false),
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
        self.0.began
    }

    /// As the person had marked it then.
    pub fn is_production(&self) -> bool {
        self.0.is_production
    }

    /// Whether an earlier run of the app has started it. Then its plan is gone, and with it
    /// what is marked as sensitive: what may have a value in it isn't shown
    /// ([`held_back`](Self::held_back)).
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
            age: self.0.began.elapsed().unwrap_or_default(),
            outlives_the_app: self.0.outlives_the_app,
        }
    }

    /// The person has read how it ended, so nothing of it is kept any more. Until then each
    /// run of the app tells them. Nothing happens while it runs.
    pub fn seen(&self) {
        if self.is_over() {
            self.0.kept.remove();
            self.0.session.all().applies.retain(|run| !Arc::ptr_eq(&run.0, &self.0));
        }
    }

    // Stopped

    /// Asks terraform to end, as Ctrl-C does: it waits for what it is at, writes the state
    /// and gives its lock back, however long that takes.
    pub fn stop(&self) -> Stop {
        if self.is_over() {
            return Stop::Over;
        }
        // On a full disk it is remembered here alone.
        let is_first = self.0.kept.note_stop().unwrap_or(true);
        if self.0.was_stopped.swap(true, Ordering::AcqRel) || !is_first {
            return Stop::WasAsked;
        }
        let stop = self.interrupt();
        if matches!(stop, Stop::NotHeard(_)) {
            self.0.was_stopped.store(false, Ordering::Release);
            self.0.kept.forget_stop();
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
        let stop = self.interrupt();
        if matches!(stop, Stop::Asked) {
            self.0.was_cut_off.store(true, Ordering::Release);
        }
        Some(stop)
    }

    fn interrupt(&self) -> Stop {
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

    // Followed

    /// Applies that an earlier run of the app has started, taken over from it, those that
    /// have ended too. For the app's start, on a thread of its own.
    pub(crate) fn find(session: &Session, runs: &Runs) -> io::Result<Vec<Self>> {
        let mut found = Vec::new();
        for (kept, marker) in Kept::take_over(&runs.folders)? {
            let Ok(launcher) = marker.launcher.parse() else { continue };
            let progress = Progress::of(None);
            let run = Self::of(session, runs, &kept, &marker, launcher, progress, true);
            let who = Who { does: Does::Apply, folder: marker.folder.clone() };
            // Whoever plans that state from now on waits for it.
            let turn = runs.turns.line_up(vec![run.0.state.clone()], who);
            session.all().applies.push(run.clone());
            let own = run.clone();
            let thread = thread::Builder::new().name("terraform apply".to_owned());
            thread.spawn(move || own.follow(None, turn))?;
            found.push(run);
        }
        Ok(found)
    }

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
            match self.goes_on() {
                Some(pause) => self.pause(pause),
                None => is_over = true,
            }
        }
        // Whoever hears of the end may delete it.
        drop(file);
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
                now.progress.held_back = board.held_back();
            });
        }
    }

    /// `None` once nothing of it runs any more, else when to look again.
    fn goes_on(&self) -> Option<Duration> {
        let is_there = match self.0.own.get() {
            Some(own) => own.exit().is_none(),
            None => self.0.launcher.is_running(),
        };
        if is_there {
            return Some(PAUSE);
        }
        if Outcome::read(&self.0.kept.outcome()).is_ok_and(|outcome| outcome.is_some()) {
            return None;
        }
        // Its launcher was killed, and terraform goes on. Where it is alone, only what it
        // has open tells of it.
        let rest = self.0.launcher.session();
        if rest.iter().any(|one| !is_provider(one)) || self.0.kept.plan_is_in_use() {
            return Some(SLOW);
        }
        if !rest.is_empty() {
            // Providers of a terraform that is gone: nobody ends them any more.
            let _ = self.0.processes.signal_session(&self.0.launcher, Signal::Kill);
        }
        None
    }

    fn pause(&self, pause: Duration) {
        match self.0.own.get().filter(|own| own.exit().is_none()) {
            Some(own) => _ = own.wait_for(pause),
            None => thread::sleep(pause),
        }
    }

    fn end(&self, told: &Told, hidden: Option<&Hidden>) -> ApplyEnd {
        let kept = &self.0.kept;
        // A launcher that was killed leaves it.
        let _ = kept.plan_is_in_use();
        let counts = self.read(|now| now.progress.counts.clone());
        let how = match Outcome::read(&kept.outcome()) {
            Ok(Some(Outcome::Ended(Exit::Code(0)))) => ApplyHow::Applied,
            Ok(Some(Outcome::Ended(Exit::Code(_)))) if self.was_stopped() => ApplyHow::Stopped,
            Ok(Some(Outcome::Ended(Exit::Code(code)))) => {
                let said = told.errors().next().map(|error| error.summary.clone());
                let said = said.or_else(|| last_error(&kept.errors(), hidden));
                ApplyHow::Failed(
                    said.unwrap_or_else(|| format!("terraform apply ended with {code}")),
                )
            }
            Ok(Some(Outcome::Ended(Exit::Signal(_)))) => ApplyHow::NotKnown(Unsaid::Killed),
            Ok(Some(Outcome::NotStarted(error))) => {
                ApplyHow::NeverBegan(io::Error::from_raw_os_error(error).to_string())
            }
            Ok(Some(Outcome::Interrupted)) => {
                ApplyHow::NeverBegan("it was stopped before it had begun".to_owned())
            }
            Ok(Some(Outcome::Ended(_)) | None) | Err(_) => {
                ApplyHow::NotKnown(match self.0.boot.as_ref().zip(this_boot().as_ref()) {
                    Some((then, now)) if then != now => Unsaid::Restarted,
                    _ => Unsaid::NotWrittenDown,
                })
            }
        };
        let was_cut_off = self.0.was_cut_off.load(Ordering::Acquire);
        let left_behind = how.leaves(counts.is_some(), was_cut_off);
        ApplyEnd { how, counts, lock: told.lock.clone(), left_behind }
    }

    /// All that it has said, read once more, with nothing masked but what looks like a
    /// secret. **For a person's press alone**: what a value marked as sensitive looks like,
    /// nobody knows any more. No agent has it, and it goes into no log and onto no
    /// clipboard by itself.
    pub fn held_back(&self) -> io::Result<Vec<String>> {
        let mut file = BufReader::new(File::open(self.0.kept.out())?);
        let lines = Lines::new(&Hidden::default());
        let mut said = Vec::new();
        let mut line = Vec::new();
        while said.len() < HELD_BACK {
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

impl ApplyHow {
    fn leaves(&self, has_counts: bool, was_cut_off: bool) -> Option<String> {
        const AGAIN: &str = "Plan it again: if the state is still locked, terraform names the \
                             lock, and you can look at it there.";
        let said = match self {
            Self::NeverBegan(_) | Self::Failed(_) => return None,
            Self::Applied if has_counts => return None,
            Self::Applied => {
                "It went well. What it did isn't in what it has said, which ends before that."
                    .to_owned()
            }
            Self::Stopped if was_cut_off => format!(
                "It was cut off: what it was making may be there and in no state, and the state \
                 may be locked in your name. {AGAIN}"
            ),
            Self::Stopped => {
                "It has ended early. What it had done stays done, and what it was at may be \
                 marked as tainted: plan again to see what is left."
                    .to_owned()
            }
            Self::NotKnown(why) => format!(
                "{} What it was making may be there and in no state. {AGAIN}",
                match why {
                    Unsaid::Restarted => {
                        "It was cut off when the computer was started again, and its state may \
                         still be locked."
                    }
                    Unsaid::Killed => {
                        "Terraform was killed, and its state may still be locked."
                    }
                    Unsaid::NotWrittenDown => {
                        "It has ended, and nobody wrote down how. Its state may still be locked."
                    }
                }
            ),
        };
        Some(said)
    }
}

fn is_provider(process: &ProcessId) -> bool {
    let name = process.program().and_then(|path| Some(path.file_name()?.to_owned()));
    name.is_some_and(|name| name.to_string_lossy().starts_with("terraform-provider-"))
}

/// What it has said beside its stream: a crash, or that it doesn't know a flag. Where
/// nobody knows any more what is secret, only a summary of terraform's own.
fn last_error(path: &Path, hidden: Option<&Hidden>) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let length = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(length.saturating_sub(ERRORS))).ok()?;
    let mut said = Vec::new();
    file.take(ERRORS).read_to_end(&mut said).ok()?;
    let said = String::from_utf8_lossy(&said).into_owned();
    match hidden {
        Some(hidden) => first_error(&hidden.by_line().redact(&said)).1,
        None if said.contains("Error:") => first_error(&said).1,
        None => None,
    }
}

impl Session {
    /// The applies that an earlier run of the app has started and whose end nobody has seen,
    /// followed from now on: for the app's start, on a thread of its own. Another Overterm
    /// that runs keeps its own.
    pub fn find_applies(&self, runs: &Runs) -> io::Result<Vec<ApplyRun>> {
        ApplyRun::find(self, runs)
    }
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
