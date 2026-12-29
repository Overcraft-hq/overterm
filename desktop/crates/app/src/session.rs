//! What was open, for the next time: `session.json` in the app's own folder,
//! and beside it what was printed in the shells.
//!
//! It is written as things change, and the texts twice a minute, so that an app
//! that is killed comes back too: with what it had a moment ago.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File, TryLockError};
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use gpui::{App, AppContext as _, Context, Entity, EntityId, WeakEntity};
use jiff::{Timestamp, ZonedDateTime};
use overterm_agents::start::{Conversation, Kept, restored};
use overterm_layout::{PaneId, SavedAgent, Session, trimmed};
use overterm_platform::{Folder, Platform};
use overterm_terminal::TerminalPane;
use overterm_window::{Recalled, Workspace};
use serde_json::Value;

use crate::agents::{Agents, kept};
use crate::kept::{sweep, write};
use crate::panes::{Open, Panes};
use crate::settings::{Changed, Settings};

pub const FILE: &str = "session.json";
const LOCK: &str = "session.lock";
const TEXTS: &str = "scrollback";
const LAST: &str = "-last";

/// From a change to the file: what changes at once is written once.
const SOON: Duration = Duration::from_secs(1);
/// From one look at what was printed to the next.
const PASS: Duration = Duration::from_secs(30);
/// The app was quit and is started again at once: the one before writes its last
/// word for so long. A program it starts just then has the lock, too, until it
/// is one of its own. Its last write is synced to the disk, which a busy
/// Windows, a scanner looking at each new file, has taken past half a second
/// for; given up on, this run restores nothing and keeps nothing, while the
/// wait costs only a second app beside a first, which is rare.
const LEAVES: Duration = Duration::from_secs(2);
/// A file being written that is untouched for so long was a killed run's.
const ABANDONED: Duration = Duration::from_secs(60);
/// More than the lines there can be of a wide screen. A larger file isn't ours.
const LARGEST: u64 = 16 << 20;

/// What the app keeps of its windows. One for all of them.
pub struct Keeper {
    /// What of it is wanted.
    settings: Entity<Settings>,
    disk: Arc<Mutex<Disk>>,
    /// In the order they were opened, which is the file's.
    windows: Vec<WeakEntity<Workspace>>,
    copies: HashMap<PaneId, Copy>,
    /// No copy is older than this.
    copied: Option<SystemTime>,
    left: Left,
    agents: Entity<Agents>,
    panes: Entity<Panes>,
    /// When the panes were looked at for their agents, and what ran in them then.
    looked: Option<(Instant, Begun)>,
    is_saving: bool,
    /// Something changed while it was being saved.
    again: bool,
    /// The last word is written: what goes now goes with the app.
    is_over: bool,
}

/// The terminals, each with when what runs in it was begun.
type Begun = Vec<(EntityId, Option<Instant>)>;

/// What the last run left.
#[derive(Default)]
struct Left {
    session: Session,
    texts: HashMap<String, String>,
    note: String,
    /// The agents that ran in it, each with what it goes on with.
    agents: Vec<(Kept, Conversation)>,
}

/// A pane's text as it is on the disk.
#[derive(Clone, Debug, Default, PartialEq)]
struct Copy {
    /// None when there was nothing to keep.
    name: Option<String>,
    /// What the pane said of itself when it was made: it says something else
    /// once more was printed.
    prints: u64,
}

/// A pane whose text is to be read, elsewhere than here.
struct Due {
    pane: PaneId,
    prints: u64,
    lines: usize,
    read: Box<dyn FnOnce() -> Option<String> + Send>,
}

fn lock<T>(it: &Mutex<T>) -> MutexGuard<'_, T> {
    it.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Keeper {
    /// Reads what was left, which blocks: once, as the app starts.
    pub fn open(
        platform: &Platform,
        settings: &Entity<Settings>,
        agents: &Entity<Agents>,
        panes: &Entity<Panes>,
        cx: &mut App,
    ) -> Entity<Self> {
        let (disk, left) = Disk::open(platform);
        cx.new(|cx: &mut Context<Self>| {
            // What was printed says nothing to the window.
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(PASS).await;
                    let looked = this.update(cx, |this, cx| {
                        // Where one is in a file says nothing to the window, either.
                        this.changed(cx);
                        let open = this.open_windows();
                        let open: Vec<&Workspace> = open.iter().map(|it| it.read(cx)).collect();
                        (this.due(&open, cx), this.disk.clone())
                    });
                    let Ok((due, disk)) = looked else { break };
                    if due.is_empty() {
                        continue;
                    }
                    let now = SystemTime::now();
                    let copied = cx.background_executor().spawn(async move { copy(due, &disk) });
                    let copied = copied.await;
                    let taken = this.update(cx, |this, cx| {
                        this.copied = Some(now);
                        this.changed(cx);
                        (this.take(copied, cx), this.disk.clone())
                    });
                    let Ok((not_kept, disk)) = taken else { break };
                    let removed = cx.background_executor().spawn(async move {
                        let disk = lock(&disk);
                        not_kept.iter().for_each(|it| disk.remove(it));
                    });
                    removed.await;
                }
            })
            .detach();
            cx.subscribe(settings, |this, _, _: &Changed, cx| this.changed(cx)).detach();
            Self {
                settings: settings.clone(),
                disk: Arc::new(Mutex::new(disk)),
                windows: Vec::new(),
                copies: HashMap::new(),
                copied: None,
                left,
                agents: agents.clone(),
                panes: panes.clone(),
                looked: None,
                is_saving: false,
                again: false,
                is_over: false,
            }
        })
    }

    /// The copies that were made, but those of panes that closed meanwhile or
    /// showed what is kept nowhere: the names of their files.
    fn take(&mut self, copied: Vec<(PaneId, Copy)>, cx: &App) -> Vec<String> {
        let open = self.open_windows();
        let shells: HashSet<PaneId> =
            open.iter().flat_map(|it| it.read(cx).shells()).map(|it| it.0).collect();
        let (kept, not): (Vec<_>, _) =
            copied.into_iter().partition(|(pane, _)| shells.contains(pane));
        self.copies.extend(kept);
        not.into_iter().filter_map(|(_, copy)| copy.name).collect()
    }

    /// The windows of the last time that have something to open. Once.
    pub fn left(&mut self, cx: &App) -> Vec<Session> {
        let left = std::mem::take(&mut self.left.session);
        if !self.settings.read(cx).restores().tabs {
            return Vec::new();
        }
        let windows = left.windows().into_iter().filter(Session::opens_any);
        let mut windows: Vec<Session> = windows.collect();
        // Of all windows together: two agents of one folder may be in two of them.
        let home = self.agents.read(cx).home().to_owned();
        let mut agents = Vec::new();
        for (folder, saved) in windows.iter_mut().flat_map(Session::agents_mut) {
            if let Some(it) = kept(saved, folder, home.clone()) {
                saved.place = agents.len();
                agents.push(it);
            }
        }
        let conversations = restored(&agents);
        self.left.agents = agents.into_iter().zip(conversations).collect();
        windows
    }

    /// One of their agents' panes is open again.
    pub fn goes_on(&self, pane: &Entity<TerminalPane>, saved: &SavedAgent, cx: &mut App) {
        let kept = self.left.agents.get(saved.place).cloned();
        let Some((kept, conversation)) = kept.filter(|it| it.0.agent.command() == saved.agent)
        else {
            return;
        };
        self.agents.update(cx, |it, cx| {
            it.goes_on(pane, kept, conversation, saved.isolation.clone(), cx);
        });
    }

    /// Prompts waited in that pane.
    pub fn waits(&self, pane: &Entity<TerminalPane>, prompts: Value, its: bool, cx: &mut App) {
        let all = self.agents.read(cx).prompts().clone();
        all.update(cx, |it, cx| it.restores(pane, prompts, its, cx));
    }

    /// Whether the panes are to be looked at: another program was begun in one, or it is
    /// a while ago, for an agent may turn to another conversation.
    fn is_due(&mut self, cx: &App) -> bool {
        let open = self.open_windows();
        let runs = |it: &Entity<Workspace>| -> Begun {
            it.read(cx).runs_since().map(|(pane, since)| (pane.entity_id(), since)).collect()
        };
        let mut now: Begun = open.iter().flat_map(runs).collect();
        now.sort();
        let is_same = |(at, then): &(Instant, Begun)| at.elapsed() < PASS / 2 && *then == now;
        let is_due = !now.is_empty() && !self.looked.as_ref().is_some_and(is_same);
        if is_due {
            self.looked = Some((Instant::now(), now));
        }
        is_due
    }

    /// What was printed in a pane of theirs, now that it is open again. Its
    /// file stays the pane's until there is a newer one.
    pub fn recall(&mut self, pane: PaneId, name: &str, cx: &App) -> Option<Recalled> {
        let lines = self.settings.read(cx).restores().lines?;
        let text = trimmed(&self.left.texts.remove(name)?, lines);
        self.copies.insert(pane, Copy { name: Some(name.to_owned()), prints: 0 });
        Some(Recalled { text, note: self.left.note.clone() })
    }

    /// A window opened.
    pub fn follow(&mut self, window: &Entity<Workspace>, cx: &mut Context<Self>) {
        self.windows.push(window.downgrade());
        cx.observe(window, |this, _, cx| this.changed(cx)).detach();
        self.changed(cx);
    }

    /// A window is about to go. One of several takes its tabs with it, as they
    /// were closed; the last keeps them, as quitting does.
    pub fn goes(&mut self, id: EntityId, window: &Workspace, cx: &mut Context<Self>) {
        self.windows.retain(|it| it.entity_id() != id);
        if self.open_windows().is_empty() {
            self.looks_now(Open::of(&[window], cx), cx);
            self.finish(&[window], cx);
        } else {
            self.changed(cx);
        }
    }

    /// The app ends: everything as it is now, before anything else is done.
    pub fn quits(&mut self, cx: &mut App) {
        look_at_places(cx);
        let windows = self.open_windows();
        let open: Vec<&Workspace> = windows.iter().map(|it| it.read(cx)).collect();
        self.looks_now(Open::of(&open, cx), cx);
        let open: Vec<&Workspace> = windows.iter().map(|it| it.read(cx)).collect();
        self.finish(&open, cx);
    }

    /// Looks at the panes once more, and at once: an agent may have ended since the last
    /// look, or turned to another conversation.
    fn looks_now(&self, open: Open, cx: &mut App) {
        if !self.is_over {
            let agents = self.panes.update(cx, |it, cx| {
                let known = it.unknown(&open)();
                it.knows(known, open, cx);
                it.agents(cx)
            });
            let found = self.agents.read(cx).conversations()(agents());
            self.agents.update(cx, |it, _| it.takes_running(found));
        }
    }

    fn finish(&mut self, open: &[&Workspace], cx: &App) {
        if std::mem::replace(&mut self.is_over, true) {
            return;
        }
        // Older ones may be on their way to the disk: these are other files.
        lock(&self.disk).run.push_str(LAST);
        let due = self.due(open, cx);
        self.copies.extend(copy(due, &self.disk));
        // It isn't the copy of a moment ago that comes back.
        self.copied = None;
        let session = self.session(open, cx);
        lock(&self.disk).end(session);
    }

    fn open_windows(&self) -> Vec<Entity<Workspace>> {
        self.windows.iter().filter_map(WeakEntity::upgrade).collect()
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        if self.is_over || std::mem::replace(&mut self.is_saving, true) {
            self.again = true;
            return;
        }
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(SOON).await;
                let look = this.update(cx, |this, cx| {
                    if this.is_over || !this.is_due(cx) {
                        return None;
                    }
                    let open = this.open_windows();
                    let open: Vec<&Workspace> = open.iter().map(|it| it.read(cx)).collect();
                    let open = Open::of(&open, cx);
                    Some((open, this.panes.clone(), this.agents.clone()))
                });
                if let Ok(Some((open, panes, agents))) = look {
                    let unknown = panes.read_with(cx, |it, _| it.unknown(&open));
                    let known = cx.background_executor().spawn(async move { unknown() }).await;
                    let look = panes.update(cx, |it, cx| {
                        it.knows(known, open, cx);
                        it.agents(cx)
                    });
                    let conversations = agents.read_with(cx, |it, _| it.conversations());
                    let look = async move { conversations(look()) };
                    let found = cx.background_executor().spawn(look).await;
                    agents.update(cx, |it, _| it.takes_running(found));
                }
                let Ok((session, disk)) = this.update(cx, |this, cx| {
                    // One that went into full screen says so when it is there.
                    look_at_places(cx);
                    this.again = false;
                    let open = this.open_windows();
                    let open: Vec<&Workspace> = open.iter().map(|it| it.read(cx)).collect();
                    (this.session(&open, cx), this.disk.clone())
                }) else {
                    break;
                };
                let written = cx.background_executor().spawn(async move {
                    lock(&disk).write(session);
                });
                written.await;
                let again = this.update(cx, |this, _| {
                    this.is_saving = this.again;
                    this.again
                });
                if !again.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    /// The shells that printed something since their copy was made.
    fn due(&mut self, open: &[&Workspace], cx: &App) -> Vec<Due> {
        let Some(lines) = self.settings.read(cx).restores().lines else {
            self.copies.clear();
            return Vec::new();
        };
        let mut due = Vec::new();
        let mut there = HashSet::new();
        for (pane, terminal) in open.iter().flat_map(|it| it.shells()) {
            there.insert(pane);
            let terminal = terminal.read(cx);
            let prints = terminal.prints();
            if self.copies.get(&pane).map_or(0, |it| it.prints) != prints {
                due.push(Due { pane, prints, lines, read: Box::new(terminal.printed(lines)) });
            }
        }
        // An agent's by now, closed, or with a secret in it.
        self.copies.retain(|pane, _| there.contains(pane));
        due
    }

    fn session(&self, open: &[&Workspace], cx: &App) -> Session {
        let keeps = self.settings.read(cx).restores().lines.is_some();
        let windows = open.iter().map(|window| {
            let shells: HashSet<PaneId> = window.shells().map(|it| it.0).collect();
            let name = |pane: PaneId| {
                self.copies.get(&pane).filter(|_| keeps && shells.contains(&pane))?.name.clone()
            };
            let agents = self.agents.read(cx);
            let prompts = agents.prompts().read(cx);
            window.session(name, |it| agents.saved(it), |it| prompts.kept(it), cx)
        });
        let all = Session::combining(windows.filter(|it| !it.tabs.is_empty()));
        let saved_at = self.copied.filter(|_| !all.scrollbacks().is_empty());
        Session { scrollback_saved_at: saved_at.map(Into::into), ..all }
    }
}

/// Each window says where it is now.
fn look_at_places(cx: &mut App) {
    for window in overterm_window::windows(cx) {
        let _ = window.update(cx, |it, window, cx| it.look_at_place(window, cx));
    }
}

/// Reads the texts and writes them. A pane whose text can't be had now, as a
/// program has the screen for itself, keeps the copy it has.
fn copy(due: Vec<Due>, disk: &Mutex<Disk>) -> Vec<(PaneId, Copy)> {
    let mut copies = Vec::new();
    for Due { pane, prints, lines, read } in due {
        let Some(text) = read() else { continue };
        let text = trimmed(&text, lines);
        let text = overterm_masking::scrub_printed(&text);
        if let Some(name) = lock(disk).keep(pane, &text) {
            copies.push((pane, Copy { name: Some(name).filter(|it| !it.is_empty()), prints }));
        }
    }
    copies
}

/// The files. Only the app that has the lock has any: of two that run beside
/// each other one would write over what the other has open.
struct Disk {
    folder: PathBuf,
    /// Held until the last word is written.
    lock: Option<File>,
    written: Option<Session>,
    /// What this run's texts begin with, so that none is a file of another's.
    run: String,
    is_over: bool,
}

impl Disk {
    fn open(platform: &Platform) -> (Self, Left) {
        let run = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
        let mut disk = Self {
            folder: platform.folders().path(Folder::Support).to_owned(),
            lock: None,
            written: None,
            run: format!("{run:x}"),
            is_over: true,
        };
        match platform.folders().make(Folder::Support).and_then(|_| disk.begin()) {
            Ok(left) => (disk, left),
            Err(error) => {
                eprintln!("overterm: what is open now won't be there the next time: {error}");
                (disk, Left::default())
            }
        }
    }

    fn begin(&mut self) -> io::Result<Left> {
        // To write, though nothing is: Windows locks no file that is only added
        // to.
        let lock = self.folder.join(LOCK);
        let held = File::options().create(true).write(true).truncate(false).open(lock)?;
        let begun = Instant::now();
        loop {
            match held.try_lock() {
                Err(TryLockError::WouldBlock) if begun.elapsed() < LEAVES => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(TryLockError::WouldBlock) => {
                    return Err(io::Error::other("another has it open"));
                }
                // A disk that knows no locks has no others to be told of,
                // either.
                Ok(()) | Err(TryLockError::Error(_)) => break self.lock = Some(held),
            }
        }
        fs::create_dir_all(self.folder.join(TEXTS))?;
        // What a run that was killed was writing when it was.
        sweep(&self.folder, ABANDONED);
        sweep(&self.folder.join(TEXTS), ABANDONED);
        let session = match self.read() {
            Ok(session) => session,
            Err(error) if error.kind() == io::ErrorKind::NotFound => Session::default(),
            Err(error) => {
                // For whoever can make something of it. Nothing is written over
                // it, and what it may name is left.
                let aside = self.folder.join(format!("session.unreadable-{}.json", self.run));
                fs::rename(self.folder.join(FILE), &aside)?;
                eprintln!("overterm: {} can't be read: {error}", aside.display());
                self.is_over = false;
                return Ok(Left::default());
            }
        };
        self.is_over = false;
        self.written = Some(session.clone());
        let names = session.scrollbacks();
        self.tidy("", &names);
        let text = |name: &str| Some((name.to_owned(), self.text(name)?));
        let texts = names.into_iter().filter_map(text).collect();
        let note = session.scrollback_saved_at.map_or_else(
            || "restored from the last session".to_owned(),
            |it| lost(&ZonedDateTime::now(), it.into()),
        );
        Ok(Left { session, texts, note, agents: Vec::new() })
    }

    fn read(&self) -> io::Result<Session> {
        Ok(serde_json::from_slice(&fs::read(self.folder.join(FILE))?)?)
    }

    /// What nothing names goes, of the texts whose names begin so.
    fn tidy(&self, begin: &str, names: &[&str]) {
        let texts = fs::read_dir(self.folder.join(TEXTS)).into_iter().flatten().flatten();
        for text in texts {
            let name = text.file_name();
            let name = name.to_string_lossy();
            if name.starts_with(begin) && !names.contains(&&*name) {
                let _ = fs::remove_file(text.path());
            }
        }
    }

    /// Writes this run's last word. A copy that was on its way when its pane
    /// went is named nowhere, and goes; what another run left isn't ours to
    /// judge here.
    fn end(&mut self, session: Session) {
        self.write(session);
        if !self.is_over {
            let names = self.written.as_ref().map(Session::scrollbacks).unwrap_or_default();
            self.tidy(self.run.trim_end_matches(LAST), &names);
        }
        self.is_over = true;
        // Said, not left to the handle's closing: Windows frees the locks of a
        // closed handle when it gets to it.
        if let Some(held) = self.lock.take() {
            let _ = held.unlock();
        }
    }

    /// The file of a text, unless its name is another place's.
    fn file(&self, name: &str) -> Option<PathBuf> {
        let is_name = Path::new(name).file_name().is_some_and(|it| it == name);
        is_name.then(|| self.folder.join(TEXTS).join(name))
    }

    fn text(&self, name: &str) -> Option<String> {
        let mut text = Vec::new();
        File::open(self.file(name)?).ok()?.take(LARGEST).read_to_end(&mut text).ok()?;
        // Whoever wrote it: it is printed again, and says no more than text.
        Some(String::from_utf8_lossy(&text).into_owned())
    }

    /// Writes a pane's text and says its name: an empty one for no text, none
    /// when it couldn't.
    fn keep(&self, pane: PaneId, text: &str) -> Option<String> {
        if self.is_over {
            return None;
        }
        if text.is_empty() {
            return Some(String::new());
        }
        let name = format!("{}-{}.txt", self.run, pane.number());
        let written = write(&self.file(&name)?, |file| io::Write::write_all(file, text.as_bytes()));
        if let Err(error) = &written {
            eprintln!("overterm: a pane's text couldn't be written: {error}");
        }
        written.ok().map(|()| name)
    }

    fn write(&mut self, session: Session) {
        if self.is_over || self.written.as_ref() == Some(&session) {
            return;
        }
        let written = write(&self.folder.join(FILE), |file| {
            serde_json::to_writer_pretty(&mut *file, &session)?;
            io::Write::write_all(file, b"\n")
        });
        if let Err(error) = written {
            return eprintln!("overterm: {FILE} couldn't be written: {error}");
        }
        let gone = self.written.replace(session);
        let names = self.written.as_ref().map(Session::scrollbacks).unwrap_or_default();
        for name in gone.iter().flat_map(Session::scrollbacks).filter(|it| !names.contains(it)) {
            self.remove(name);
        }
    }

    fn remove(&self, name: &str) {
        if let Some(file) = self.file(name) {
            let _ = fs::remove_file(file);
        }
    }
}

/// Under a text that no quitting saved: how old it is.
fn lost(now: &ZonedDateTime, saved: SystemTime) -> String {
    let saved = Timestamp::try_from(saved).unwrap_or(Timestamp::UNIX_EPOCH);
    let saved = saved.to_zoned_datetime(now.time_zone().clone());
    let form = if saved.date() == now.date() { "%H:%M" } else { "%-d %B, %H:%M" };
    let time = saved.strftime(form);
    format!(
        "restored from {time}: Overterm didn't quit cleanly, anything printed after that is lost"
    )
}

#[cfg(test)]
mod tests;
