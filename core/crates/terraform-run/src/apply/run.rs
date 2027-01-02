//! An apply on its way, whether this app has started it or one before it.
//!
//! Both follow it alike: the file that it writes to is read as it grows, until nothing of it
//! runs any more. Then the launcher has written down an exit code. **It went well where that
//! is 0 and terraform has said so too**: its last words are what it did, once the state was
//! saved. A script before it may end with 0 while terraform is still at it, and what it says
//! may be cut short by a full disk. Without either **it is not known** how it ended: never that
//! it went well, and never that it failed.
//!
//! **Nothing here kills an apply.** It hears one interrupt when a person says so, and a
//! second when they have been told what that does. That it was interrupted is written down
//! before it is, for the app that comes after this one: its first would be the second.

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
use overterm_platform::watch::{Detail, Watch, Watcher};
use overterm_platform::{Folder, Folders, this_boot};
use overterm_terraform::closing::Ours;
use overterm_terraform::diagnostic::Own;
use overterm_terraform::hidden::Hidden;
use overterm_terraform::lock::Lock;
use overterm_terraform::said::escaped;
use overterm_terraform::stream::{Counts, HELD_BACK, Lines};

use super::NotApplied;
use super::kept::{Kept, Life, Marker, Other, State, applies, is_provider, is_terraforms};
use super::progress::Progress;
use super::unsaved::{Ended, Lying, Unsaved};
use crate::heard::{Board, Ears, Told};
use crate::log::{self, By, Went, What};
use crate::long::real;
use crate::run::{Runs, first_error};
use crate::session::{Place, Session, Shown, Watched};
use crate::turns::{Does, Place as Turn, Shared, Who};

/// How often its file is looked at.
const PAUSE: Duration = Duration::from_millis(100);
/// How often what runs is, once its launcher is gone.
const SLOW: Duration = Duration::from_millis(500);
/// How often it is looked whether another app that has applies still runs.
const OTHERS: Duration = Duration::from_secs(2);
/// How often there are any, where the system can't watch the folder.
const UNWATCHED: Duration = Duration::from_secs(30);
/// Within so long its launcher has started terraform, or something is wrong with it.
const BEGINS: Duration = Duration::from_secs(5);
/// Of its errors only the end is read.
const ERRORS: u64 = 16 << 10;
/// So many lines are read again of what was held back, each no longer than this.
const LINES: usize = 5_000;
const LONGEST_LINE: u64 = 1 << 20;

/// Clones are the same one. It is followed on a thread of its own, whoever has it.
#[derive(Clone)]
pub struct ApplyRun(Arc<Inner>);

struct Inner {
    id: String,
    logged: usize,
    session: Session,
    processes: Processes,
    folders: Folders,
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
    /// Why nobody can stop it, in words that name its process. [`stop`](ApplyRun::stop) does
    /// nothing then, and isn't to be offered.
    pub out_of_reach: Option<String>,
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
    /// All of it, and the state is saved. Terraform couldn't release the state's lock.
    StillLocked,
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
    /// It ended with 0 and hasn't said what it did: a full disk had no room for that, or it
    /// was a script and terraform was never there.
    NotSaid,
    /// Its launcher was killed, or the disk had no room for a line, or what was started had
    /// ended before terraform: what that ended with says nothing of it.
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
    /// Nothing was sent, for it can't be written down that it is: the disk is full, say. An
    /// Overterm that is started after this one wouldn't know of it, and its first Stop would
    /// be terraform's second, at which it gives up. The person is asked whether to stop it
    /// [all the same](ApplyRun::stop_unnoted).
    NotNoted(io::Error),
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
        let begun = thread.map_err(NotApplied::Kept);
        let begun = begun.and_then(|_| held.release().map_err(NotApplied::Start));
        let detached = begun.inspect_err(|why| {
            session.log().end(run.0.logged, Went::Badly, &why.to_string());
        })?;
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
        let by = if is_found { By::Before } else { By::Person };
        let logged = session.log().begin(What::Apply, place.clone(), by, marker.began());
        let own = || Shared::Folder(crate::long::real(marker.folder.clone()));
        Self(Arc::new(Inner {
            id: session.new_id("ap"),
            logged,
            session: session.clone(),
            processes: runs.processes.clone(),
            folders: runs.folders.clone(),
            place,
            state: marker.identity().map_or_else(own, Shared::State),
            marker,
            is_found,
            launcher,
            own: OnceLock::new(),
            was_stopped: AtomicBool::new(kept.was_interrupted(false)),
            was_cut_off: AtomicBool::new(kept.was_interrupted(true)),
            kept: kept.clone(),
            now: Watched::new(ApplyNow { progress, out_of_reach: None, end: None }),
        }))
    }

    pub fn id(&self) -> &str {
        &self.0.id
    }

    pub(crate) fn logged(&self) -> usize {
        self.0.logged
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

    /// For [`question`](overterm_terraform::closing::question).
    pub fn ours(&self) -> Ours {
        Ours {
            root: self.0.place.name().to_owned(),
            age: self.began().elapsed().unwrap_or_default(),
            outlives_the_app: self.0.marker.outlives_the_app,
        }
    }

    /// The person has read how it ended, so nothing of it is kept any more. Until then each
    /// run of the app tells them. Nothing happens while it runs, nor while its
    /// [state isn't saved](Unsaved): that is for [`state_was_saved`](Self::state_was_saved).
    pub fn seen(&self) {
        let is_unsaved = |end: &ApplyEnd| end.unsaved.is_some();
        if self.read(|now| now.end.as_ref().is_some_and(|end| !is_unsaved(end))) {
            self.let_go();
        }
    }

    /// The person says that its state is where it belongs by now, or that they have seen to
    /// it. From here on its state may be applied to again, and what was kept of it is
    /// deleted, but for a state that terraform has printed: that stays for a week.
    ///
    /// Not while an `errored.tfstate` still lies in the folder, which is said by its path: it
    /// isn't pushed, or not deleted since, and the next apply may need the place.
    pub fn state_was_saved(&self) -> Result<(), PathBuf> {
        if !self.is_over() {
            return Ok(());
        }
        if let Some(lying) = Lying::in_folder(&self.0.marker.folder) {
            return Err(lying.path);
        }
        let was_said = |end: &ApplyEnd| matches!(end.unsaved, Some(Unsaved::Said(_)));
        if self.read(|now| now.end.as_ref().is_some_and(was_said)) {
            self.0.kept.keep_for_a_while();
        }
        self.let_go();
        Ok(())
    }

    /// Writes down once more what has become of its state, where that couldn't be, and puts
    /// what it has printed where nobody empties a folder.
    pub(super) fn look_after(&self) {
        let Some(unsaved) = self.read(|now| now.end.as_ref().map(|end| end.unsaved.clone())) else {
            return;
        };
        let _ = self.0.kept.note_state(unsaved.as_ref());
        let safe = unsaved.and_then(|unsaved| self.0.kept.save_what_was_said(&unsaved));
        let Some(safe) = safe else { return };
        self.0.now.change(|now| {
            if let Some(end) = &mut now.end {
                end.unsaved = Some(safe);
                end.left_behind = self.left_behind(end);
            }
        });
    }

    /// Whether what it has printed, the only copy of its state, is where it may be deleted.
    fn is_in_danger(&self) -> bool {
        let is_so = |end: &ApplyEnd| matches!(&end.unsaved, Some(Unsaved::Said(path)) if *path == self.0.kept.out());
        let is_followed = self.0.session.all().followed.contains(self.0.kept.name());
        is_followed && self.read(|now| now.end.as_ref().is_some_and(is_so))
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
        if self.has_ended() {
            return Stop::Over;
        }
        if self.was_stopped() {
            return Stop::WasAsked;
        }
        match self.0.kept.note_interrupt(false) {
            Ok(true) => self.stop_unnoted(),
            Ok(false) => {
                self.0.was_stopped.store(true, Ordering::Release);
                Stop::WasAsked
            }
            Err(error) => Stop::NotNoted(error),
        }
    }

    /// The same for a person who has read what [`Stop::NotNoted`] means.
    pub fn stop_unnoted(&self) -> Stop {
        if self.has_ended() {
            return Stop::Over;
        }
        if self.0.was_stopped.swap(true, Ordering::AcqRel) {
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
        if self.has_ended() {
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

    /// Whether terraform has ended, though that may not be told yet. Its launcher looks for a
    /// moment who is left then, and hears nothing: that is waited for, a second or so.
    fn has_ended(&self) -> bool {
        if self.is_over() {
            return true;
        }
        let deadline = Instant::now() + BEGINS;
        let outcome = self.0.kept.outcome();
        while self.launcher_runs() {
            let has_ended = match Began::read(&outcome) {
                // Behind a script there may be another, which is written down in its place.
                Ok(Began::As(terraform)) => !terraform.is_running(),
                // Not begun yet, or the outcome is there: that is written down first.
                Ok(Began::No) => Outcome::read(&outcome).is_ok_and(|it| it.is_some()),
                Ok(Began::Starting) | Err(_) => false,
            };
            if !has_ended || Instant::now() > deadline {
                return false;
            }
            thread::sleep(Duration::from_millis(10));
        }
        // What nobody has heard of yet may be about to begin behind a script.
        let has_begun = self.read(|now| !now.progress.rows.is_empty());
        let life = self.0.kept.life(&self.0.launcher, false, &self.0.marker.tool);
        life == Life::Over && (has_begun || self.0.kept.left(&self.0.launcher).is_empty())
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
            if !self.launcher_runs() {
                // Killed, or gone with what it had started: whatever is left of its session
                // hears it.
                let rest = self.0.launcher.session();
                return match began {
                    Ok(Began::No) => rest.iter().any(|one| self.is_terraforms(one)),
                    // Not another's, which has the launcher's number by now.
                    Ok(Began::As(terraform)) => rest.contains(&terraform),
                    Ok(Began::Starting) | Err(_) => !rest.is_empty(),
                };
            }
            match began {
                Ok(Began::As(_)) => return true,
                // It couldn't be written down any further, or read, and has begun by now.
                _ if Instant::now() > deadline => return !matches!(began, Ok(Began::No)),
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
        let mut providers = Vec::new();
        let mut has_ended = false;
        let mut was_behind = false;
        let mut begins_until = None;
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
            let launcher_runs = self.launcher_runs();
            if !launcher_runs && !has_ended {
                // All that it said itself is read before anything is made of its end.
                has_ended = true;
                continue;
            }
            let life = self.0.kept.life(&self.0.launcher, launcher_runs, &self.0.marker.tool);
            match life {
                Life::Launched => self.pause(),
                Life::Behind if self.has_said_its_end(&board) => is_over = true,
                Life::Alone | Life::Behind => {
                    was_behind |= life == Life::Behind;
                    self.note_who_goes_on();
                    self.note_providers(&mut providers);
                    thread::sleep(SLOW);
                }
                Life::Over if self.may_begin_yet(&board, &mut begins_until) => {
                    thread::sleep(PAUSE);
                }
                Life::Over => is_over = true,
            }
        }
        let is_gone = file.is_none();
        // Whoever hears of the end may delete it.
        drop(file);
        // Those of a terraform whose launcher was killed: nobody else ends them. They were
        // seen while it ran, each by its number and its start. One whose parent goes on is
        // of use to that.
        let rest = self.0.launcher.session();
        for provider in providers {
            // An orphan is given to a process of the system's. Not on Windows, where it has
            // no parent any more.
            let is_left = |parent: &ProcessId| cfg!(windows) || rest.contains(parent);
            if !provider.parent().is_some_and(|parent| is_left(&parent)) {
                provider.kill();
            }
        }
        // Before the state is free: whoever gets the turn next is to know of it.
        self.0.session.wrote(&self.0.place, Some(self.0.state.clone()));
        let turn = ears.end();
        self.tell(&board);
        let mut told = board.told();
        told.is_cut |= is_gone;
        let end = self.end(&told, hidden, was_behind);
        // Not before it is known what has become of the state. Whoever hears of the end finds
        // it free.
        drop(turn);
        let (went, words) = log::of_an_apply(&end);
        self.0.session.log().end(self.0.logged, went, &words);
        self.0.now.change(|now| (now.out_of_reach, now.end) = (None, Some(end)));
        while self.is_in_danger() {
            thread::sleep(UNWATCHED);
            self.look_after();
        }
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

    /// Whether terraform has come to its end by its own last words: it has said what it did,
    /// or it has failed and said why. Whoever has its name then was left by a provisioner,
    /// and isn't waited for.
    fn has_said_its_end(&self, board: &Board) -> bool {
        let has_failed = || !matches!(self.outcome(), Some(Outcome::Ended(Exit::Code(0))));
        self.read(|now| now.progress.counts.is_some())
            || (board.so_far(|told| told.has_said_why) && has_failed())
    }

    /// Whether somebody that was left is about to become terraform, or to start it: what a
    /// script has put in the background has the script's name for a moment. Not once anything
    /// was said, for then terraform was there and had its own.
    fn may_begin_yet(&self, board: &Board, until: &mut Option<Instant>) -> bool {
        let is_somebody = || self.0.kept.left(&self.0.launcher).iter().any(|one| !is_provider(one));
        !board.so_far(|told| told.has_begun)
            && Instant::now() < *until.get_or_insert_with(|| Instant::now() + BEGINS)
            && is_somebody()
    }

    fn is_terraforms(&self, process: &ProcessId) -> bool {
        is_terraforms(process, &self.0.marker.tool)
    }

    /// The terraform that goes on without its launcher can't be interrupted on Windows, and
    /// is by its session elsewhere.
    fn note_who_goes_on(&self) {
        if !cfg!(windows) || self.read(|now| now.out_of_reach.is_some()) {
            return;
        }
        let its_own = match Began::read(&self.0.kept.outcome()) {
            Ok(Began::As(terraform)) => Some(terraform),
            _ => None,
        };
        let left = self.0.kept.left(&self.0.launcher);
        let it = its_own.or_else(|| left.into_iter().find(|one| self.is_terraforms(one)));
        let name = it.as_ref().and_then(name).unwrap_or_else(|| "terraform".to_owned());
        let why = format!(
            "Overterm can't stop it: Windows asks a program to end only through what has started \
             it, and that is gone. It is {name}, and goes on until it is done."
        );
        self.0.now.change(|now| now.out_of_reach = Some(why));
    }

    /// Which providers a terraform has whose launcher is gone.
    fn note_providers(&self, providers: &mut Vec<ProcessId>) {
        let mut all = self.0.launcher.session();
        all.extend(self.0.kept.left(&self.0.launcher));
        if let Ok(Began::As(terraform)) = Began::read(&self.0.kept.outcome()) {
            // Windows knows nobody's session but by whose children they are.
            all.extend(terraform.session());
        }
        for one in all.into_iter().filter(is_provider) {
            if !providers.contains(&one) {
                providers.push(one);
            }
        }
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

    /// How terraform ended, as its launcher wrote it down. `None`: nobody knows.
    fn outcome(&self) -> Option<Outcome> {
        let file = self.0.kept.outcome();
        match (Outcome::read(&file), Began::read(&file)) {
            (Ok(Some(outcome)), _) => Some(outcome),
            // Written before terraform is started, or it isn't. So whatever the launcher
            // ended with, that was all.
            (Ok(None), Ok(Began::No)) => Some(Outcome::Interrupted),
            // On a full disk it couldn't write it down, and an app that is its parent sees
            // the code that it ended with itself. Not on Windows: what is killed there ends
            // with whatever code its killer likes.
            (Ok(None), Ok(_)) if cfg!(unix) => match self.0.own.get()?.exit()? {
                Exit::Code(code @ 0..=1) => Some(Outcome::Ended(Exit::Code(code))),
                _ => None,
            },
            _ => None,
        }
    }

    /// `was_behind`: terraform went on after what was started had ended.
    fn end(&self, told: &Told, hidden: Option<&Hidden>, was_behind: bool) -> ApplyEnd {
        /// What an interrupt ends a program with that doesn't hear them yet: a signal, or on
        /// Windows a code (`STATUS_CONTROL_C_EXIT`).
        const INTERRUPTED: Exit = match cfg!(windows) {
            true => Exit::Code(0xC000_013A_u32.cast_signed()),
            false => Exit::Signal(2),
        };
        let kept = &self.0.kept;
        // A launcher that was killed leaves it.
        let _ = kept.plan_is_in_use();
        let outcome = self.outcome();
        let said_beside = last_error(&kept.errors(), hidden);
        let counts = self.read(|now| now.progress.counts.clone());
        let left = Outcome::left(&kept.outcome()).unwrap_or_default();
        // It may have ended before anybody looked: while no app was there, say. Then its last
        // words are there all the same, and the code is that of the script before it.
        let was_behind =
            was_behind || (!left.is_empty() && counts.is_some() && told.errors().next().is_none());
        let how = match outcome {
            Some(Outcome::Ended(code))
                if told.is_only_locked() && (was_behind || code == Exit::Code(1)) =>
            {
                ApplyHow::StillLocked
            }
            // The code is another's, and its last words are its own.
            Some(Outcome::Ended(_)) if was_behind => match counts {
                Some(_) => ApplyHow::Applied,
                None => ApplyHow::NotKnown(Unsaid::NotWrittenDown),
            },
            Some(Outcome::Ended(Exit::Code(0))) => match counts {
                Some(_) => ApplyHow::Applied,
                None => ApplyHow::NotKnown(Unsaid::NotSaid),
            },
            Some(Outcome::Ended(Exit::Code(1))) if self.was_stopped() => ApplyHow::Stopped,
            Some(Outcome::Ended(Exit::Code(1))) => {
                ApplyHow::Failed(why(told, said_beside.as_deref()))
            }
            // Terraform hears interrupts from its first moments on, before it looks at
            // anything. One that ends it came before those, unless it has said something:
            // then it was a script before it that died, or somebody has killed it.
            Some(Outcome::Ended(INTERRUPTED)) if self.was_stopped() && !told.has_begun => {
                ApplyHow::NeverBegan("it was stopped before it had begun".to_owned())
            }
            Some(Outcome::Ended(INTERRUPTED | Exit::Signal(_))) => {
                ApplyHow::NotKnown(Unsaid::Killed)
            }
            Some(Outcome::Ended(Exit::Code(code))) => ApplyHow::NotKnown(Unsaid::Crashed(code)),
            Some(Outcome::NotStarted(error)) => {
                ApplyHow::NeverBegan(io::Error::from_raw_os_error(error).to_string())
            }
            Some(Outcome::Interrupted) => ApplyHow::NeverBegan(
                "its launcher had ended before it had started terraform".to_owned(),
            ),
            Some(Outcome::Ended(Exit::Unknown)) | None => {
                let boots = self.0.marker.boot.as_ref().zip(this_boot());
                ApplyHow::NotKnown(match boots {
                    Some((then, now)) if *then != now => Unsaid::Restarted,
                    _ => Unsaid::NotWrittenDown,
                })
            }
        };
        let unsaved = match how {
            ApplyHow::Applied | ApplyHow::StillLocked | ApplyHow::NeverBegan(_) => None,
            // One that was told of already may be half mended.
            _ => match kept.state() {
                State::Unsaved(unsaved) => Some(unsaved),
                State::Saved => None,
                State::NotLooked => {
                    let ended = Ended {
                        may_have_failed: true,
                        is_end_unknown: matches!(how, ApplyHow::NotKnown(_)),
                        has_said_other: said_beside.is_some(),
                        was_alone: self.was_alone(),
                    };
                    Unsaved::find(kept, &self.0.marker.folder, told, ended)
                }
            },
        };
        // On a full disk it can't, and to others this one goes on.
        let _ = kept.note_state(unsaved.as_ref());
        let still_running: Vec<String> = left.iter().filter_map(name).collect();
        let lock = told.lock.clone();
        let mut end = ApplyEnd { how, counts, lock, unsaved, still_running, left_behind: None };
        end.left_behind = self.left_behind(&end);
        end
    }

    /// What the person has to know of what it left.
    fn left_behind(&self, end: &ApplyEnd) -> Option<String> {
        let was_cut_off = self.0.was_cut_off.load(Ordering::Acquire);
        let said = end.how.leaves(was_cut_off, end.unsaved.is_some());
        let mut said: Vec<String> = said.into_iter().collect();
        if let Some(unsaved) = &end.unsaved {
            said.push(unsaved.way(self.0.marker.belongs()));
            said.push(
                "Overterm applies nothing to this state until you say that it is saved.".into(),
            );
        }
        if !end.still_running.is_empty() {
            said.push(format!("It has left running: {}.", end.still_running.join(", ")));
        }
        (!said.is_empty()).then(|| said.join(" "))
    }

    /// Whether no other apply was in its folder that may have written an `errored.tfstate`
    /// too: one of another workspace.
    fn was_alone(&self) -> bool {
        let kept = &self.0.kept;
        let Ok(others) = Kept::others(&self.0.folders, Some(kept.name())) else { return false };
        let folder = real(self.0.marker.folder.clone());
        let in_it = |other: &Other| real(other.marker.folder.clone()) == folder;
        let mut may_have = others.iter().filter(|other| in_it(other));
        !may_have.any(|other| {
            let has_left =
                matches!(other.unsaved, Some(Unsaved::File(..) | Unsaved::Unclaimed(..)));
            other.goes_on || has_left
        })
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

/// The first of terraform's own words for it.
fn why(told: &Told, beside: Option<&str>) -> String {
    let mut errors = told.errors().filter(|error| error.own != Some(Own::NotSavedAtOnce));
    match errors.next().map(|error| &*error.summary).or(beside) {
        Some(HELD_BACK) => format!("terraform says why {HELD_BACK}"),
        Some(said) => said.to_owned(),
        None => "terraform apply ended with 1".to_owned(),
    }
}

impl ApplyHow {
    /// What the person has to know of it. To plan again is good advice only where the state
    /// is where it belongs.
    fn leaves(&self, was_cut_off: bool, is_unsaved: bool) -> Option<String> {
        const LOCK: &str = "Plan it again: if the state is still locked, terraform names the \
                            lock, and you can look at it there.";
        let (said, then) = match self {
            Self::Applied | Self::NeverBegan(_) | Self::Failed(_) => return None,
            Self::StillLocked => (
                "It was applied and the state is saved. Terraform couldn't release the state's \
                 lock."
                    .to_owned(),
                LOCK,
            ),
            Self::Stopped if was_cut_off => (
                "It was cut off: what it was making may be there and in no state, and the state \
                 may be locked in your name."
                    .to_owned(),
                LOCK,
            ),
            Self::Stopped => (
                "It has ended early. What it had done stays done, and what it was at may be \
                 marked as tainted."
                    .to_owned(),
                "Plan again to see what is left.",
            ),
            Self::NotKnown(why) => {
                let why = match why {
                    Unsaid::Restarted => {
                        "It was cut off when the computer was started again.".to_owned()
                    }
                    Unsaid::Killed => "Terraform was killed.".to_owned(),
                    Unsaid::Crashed(code) => {
                        format!("Terraform has crashed: it ended with {code}.")
                    }
                    Unsaid::NotSaid => {
                        "It ended with 0 and never said that it was done.".to_owned()
                    }
                    Unsaid::NotWrittenDown => "It has ended, and nobody wrote down how.".to_owned(),
                };
                let said = format!(
                    "{why} What it was making may be there and in no state, and the state may \
                     still be locked."
                );
                (said, LOCK)
            }
        };
        Some(if is_unsaved { said } else { format!("{said} {then}") })
    }
}

/// `cloudflared (process 4242)`, where it still runs.
fn name(process: &ProcessId) -> Option<String> {
    let program = process.program()?;
    let name = program.file_name()?.to_string_lossy().into_owned();
    Some(format!("{} (process {})", escaped(&name), process.pid()))
}

/// What it has said beside its stream: that it doesn't know a flag, or a version manager's
/// words. Without the values that are secret only that there is something.
fn last_error(path: &Path, hidden: Option<&Hidden>) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let start = file.metadata().ok()?.len().saturating_sub(ERRORS);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut said = Vec::new();
    file.take(ERRORS).read_to_end(&mut said).ok()?;
    let said = String::from_utf8_lossy(&said);
    // What it begins in the middle of may be the end of a value, which nobody knows by
    // that.
    let whole = if start == 0 { &*said } else { said.split_once('\n')?.1 };
    match hidden {
        Some(hidden) => first_error(&hidden.by_line().redact(whole)).1,
        None => (!whole.trim().is_empty()).then(|| HELD_BACK.to_owned()),
    }
}

/// Told of each apply that is found.
pub(crate) type OnFound = Arc<dyn Fn(ApplyRun) + Send + Sync>;

/// Looks for the applies of others [until it is dropped](Session::find_applies). What was
/// found is followed on.
#[must_use = "it looks for them until it is dropped"]
#[derive(Debug)]
pub struct Finding {
    tell: mpsc::Sender<Look>,
    session: Session,
    is_over: Arc<AtomicBool>,
}

#[derive(Debug, PartialEq, Eq)]
enum Look {
    Again,
    Stop,
}

impl Drop for Finding {
    /// Once this returns nothing more is taken over. It waits for that alone, never for who
    /// is told: one that was found just before may still be told of.
    fn drop(&mut self) {
        self.is_over.store(true, Ordering::Release);
        let _ = self.tell.send(Look::Stop);
        drop(self.session.finding().lock());
    }
}

impl Session {
    /// Looks for the applies that another run of the app has started and whose end nobody has
    /// seen, and follows them from now on. `on_found` is told of each, on some thread: now,
    /// and later, until what this returns is dropped. An Overterm beside it keeps its own
    /// until it ends. For the app's start, on a thread of its own. A plan and an apply look
    /// again by themselves.
    pub fn find_applies(
        &self,
        runs: &Runs,
        on_found: impl Fn(ApplyRun) + Send + Sync + 'static,
    ) -> io::Result<Finding> {
        self.all().on_found = Some(Arc::new(on_found));
        runs.folders.make(Folder::Support)?;
        let folder = applies(&runs.folders);
        std::fs::create_dir_all(&folder)?;
        // Told when another app writes one down, and asks for nothing until then.
        let (tell, told) = mpsc::channel();
        let tells = tell.clone();
        let watch = Watch::new(folder, Detail::Folders);
        let watcher = Watcher::start(watch, move |_| _ = tells.send(Look::Again));
        // Before what is there is taken over: an app that ends in between is looked at once
        // more.
        let has_another = |runs: &Runs| Kept::has_another_app(&runs.folders).unwrap_or(true);
        let mut is_another = has_another(runs);
        self.find_again(runs)?;
        let is_over = Arc::new(AtomicBool::new(false));
        let finding = Finding { tell, session: self.clone(), is_over: is_over.clone() };
        let (session, runs) = (self.clone(), runs.clone());
        let look = move || {
            loop {
                // Nobody tells that an app has ended, nor of anything without a watcher.
                let heard = match (&watcher, is_another) {
                    (Ok(_), false) => told.recv().ok(),
                    (Ok(_), true) => told.recv_timeout(OTHERS).ok(),
                    (Err(_), _) => told.recv_timeout(UNWATCHED).ok(),
                };
                // Many are told of one after the other.
                if heard.into_iter().chain(told.try_iter()).any(|look| look == Look::Stop) {
                    return;
                }
                is_another = has_another(&runs);
                let _ = session.find_unless(&runs, &is_over);
            }
        };
        thread::Builder::new().name("terraform applies".to_owned()).spawn(look)?;
        Ok(finding)
    }

    /// Takes over what an app has left that is gone.
    pub(crate) fn find_again(&self, runs: &Runs) -> io::Result<()> {
        self.find_unless(runs, &AtomicBool::new(false))
    }

    fn find_unless(&self, runs: &Runs, is_over: &AtomicBool) -> io::Result<()> {
        let mut found = Vec::new();
        {
            // One after the other: two would both follow what they find.
            let _alone = self.finding().lock().unwrap_or_else(PoisonError::into_inner);
            if is_over.load(Ordering::Acquire) {
                return Ok(());
            }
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
                    self.log().forget(run.0.logged);
                    continue;
                }
                let mut all = self.all();
                all.followed.insert(kept.name().to_owned());
                all.applies.push(run.clone());
                found.push(run);
            }
        }
        // It may ask for anything here, this too.
        let on_found = self.all().on_found.clone();
        if let Some(on_found) = on_found {
            found.into_iter().for_each(|run| on_found(run));
        }
        Ok(())
    }

    /// The person says that the computer is gone on which `apply` was begun, or that it is
    /// this one, from a backup: they were asked [with its name and the
    /// time](super::Elsewhere::if_it_is_gone). It is found then as one whose end nobody knows, and
    /// blocks until they have seen to its state.
    pub fn its_computer_is_gone(&self, runs: &Runs, apply: &super::Elsewhere) -> io::Result<()> {
        Kept::adopt(&runs.folders, &apply.name)?;
        self.find_again(runs)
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
            Self::StillLocked => out.write_str("applied, and its state may still be locked"),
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
