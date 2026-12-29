//! The terraforms that somebody runs in a terminal and that write a state. Each makes the
//! older plans of that state old and is listed with what Overterm runs itself
//! (`overterm_terraform_run::Typed`).
//!
//! Two tell of one. **The tree below a pane's shell** says which state it is, and shows what
//! a script or an agent runs too. **The line that the shell marks** says that there was one
//! which ended before anybody looked, and then nobody knows its state: a variable may have
//! taken it anywhere in the checkout. The tree is read while something runs in a pane whose
//! checkout has Terraform's files, and no longer.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use ghostty_vt::{CommandStep, Event};
use gpui::{App, AppContext as _, Context, Entity, EntityId, Task, WeakEntity};
use overterm_activity::process::Id;
use overterm_activity::system::{self, System};
use overterm_activity::table::Table;
use overterm_activity::terraform::running;
use overterm_git::program::Git;
use overterm_platform::is_this_machine;
use overterm_platform::process::{Cancel, ProcessId};
use overterm_terminal::{PaneEvent, TerminalPane};
use overterm_terraform::command::{Command, command, commands};
use overterm_terraform::disk::checkout_at;
use overterm_terraform::roots::{LIST, Listing};
use overterm_terraform::running::Process;
use overterm_terraform_run::session::Session;
use overterm_terraform_run::{Typed, Wrote, writes_a_state};

use crate::settings::Settings;

/// When it is looked after a command began: some are over soon.
const SOON: [Duration; 4] = [
    Duration::from_millis(100),
    Duration::from_millis(300),
    Duration::from_millis(700),
    Duration::from_millis(1500),
];
/// And from then on.
const OFTEN: Duration = Duration::from_secs(2);
/// For so long a checkout without Terraform's files is taken to have none.
const NONE_FOR: Duration = Duration::from_secs(60);

/// Those of this user's that write now, and which of `roots` each is below.
pub(super) fn below(
    system: &Arc<dyn System>,
    roots: &[ProcessId],
) -> (Vec<(Id, Process, Option<usize>)>, Table) {
    let own = running(system).map(|it| it.own).unwrap_or_default();
    let own: Vec<_> = own.into_iter().filter(|it| it.command.is_write()).collect();
    if own.is_empty() {
        return Default::default();
    }
    let table = system.processes().unwrap_or_default().into_iter().map(|it| it.process);
    let table = Table::new(table.collect());
    let place = |it: Process| {
        let id = table.with_pid(it.number)?.id;
        let is_below = |root: &ProcessId| {
            root.pid() == id.pid
                || table.with_pid(root.pid()).is_some_and(|root| table.descends(id, root.id))
        };
        Some((id, it, roots.iter().position(is_below)))
    };
    let own = own.into_iter().filter_map(place).collect();
    (own, table)
}

/// What a line would have terraform write, by its words.
#[derive(Clone, Debug)]
struct Line {
    writes: Vec<Command>,
    /// Where the pane was, and wherever the line goes first.
    folders: Vec<PathBuf>,
    began: SystemTime,
    /// It is all the line is: what the shell says of its end is said of this one.
    is_alone: bool,
}

impl Line {
    fn read(line: &str, folder: &Path, home: &Path) -> Self {
        let mut writes = commands(line);
        // `make apply`, where nothing in it is sure to be one.
        if writes.is_empty() {
            writes.extend(command(line));
        }
        writes.retain(writes_a_state);
        let mut folders = vec![folder.to_owned()];
        let all = overterm_command_line::commands(line);
        for one in &all {
            let goes = matches!(&*one.tool, "cd" | "pushd");
            let Some(to) = one.arguments.first().filter(|_| goes) else { continue };
            let last = folders.last().map_or(folder, PathBuf::as_path);
            let to = match to.strip_prefix('~') {
                Some(rest) => home.join(rest.trim_start_matches('/')),
                None => last.join(to),
            };
            folders.push(to);
        }
        Self { writes, folders, began: SystemTime::now(), is_alone: all.len() == 1 }
    }
}

struct Pane {
    pane: WeakEntity<TerminalPane>,
    folder: PathBuf,
    /// It is at its prompt, by its shell's own word.
    rests: bool,
    line: Option<Line>,
}

/// One for the app.
pub struct Writes {
    seen: Arc<Mutex<Seen>>,
    settings: Entity<Settings>,
    home: PathBuf,
    panes: HashMap<EntityId, Pane>,
    /// The lines that have ended since the last look, with what they said.
    ended: Vec<Ended>,
    looking: Option<Task<()>>,
    /// It is to be looked once more, right after.
    again: bool,
    next: Option<Task<()>>,
}

struct Ended {
    pane: EntityId,
    line: Line,
    code: Option<i32>,
}

/// A pane as a look takes it.
struct Looked {
    pane: EntityId,
    root: Option<ProcessId>,
    folder: PathBuf,
    rests: bool,
}

impl Writes {
    pub fn new(
        session: &Session,
        git: Option<Git>,
        settings: &Entity<Settings>,
        home: &Path,
        cx: &mut App,
    ) -> Entity<Self> {
        let seen = Seen {
            system: system::here(),
            session: session.clone(),
            git,
            home: home.to_owned(),
            running: HashMap::new(),
            passed: HashSet::new(),
            ran: HashMap::new(),
            has: HashMap::new(),
        };
        let (settings, home) = (settings.clone(), home.to_owned());
        cx.new(|_| Self {
            seen: Arc::new(Mutex::new(seen)),
            settings,
            home,
            panes: HashMap::new(),
            ended: Vec::new(),
            looking: None,
            again: false,
            next: None,
        })
    }

    /// Hears of what runs in `pane` from now on, which began in `folder`.
    pub fn follows(
        &mut self,
        pane: &Entity<TerminalPane>,
        folder: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        let id = pane.entity_id();
        let folder = folder.unwrap_or_else(|| self.home.clone());
        let its = Pane { pane: pane.downgrade(), folder, rests: false, line: None };
        self.panes.insert(id, its);
        cx.subscribe(pane, move |this, _, event: &PaneEvent, cx| {
            if let PaneEvent::Said(said) = event {
                this.hears(id, said, cx);
            }
        })
        .detach();
        cx.observe_release(pane, move |this, _, cx| {
            let line = this.panes.remove(&id).and_then(|it| it.line);
            this.ended.extend(line.map(|line| Ended { pane: id, line, code: None }));
            this.look(cx);
        })
        .detach();
        // Its shell may never say when something runs.
        self.look_in(OFTEN, cx);
    }

    fn hears(&mut self, id: EntityId, said: &Event, cx: &mut Context<Self>) {
        let Some(pane) = self.panes.get_mut(&id) else { return };
        match said {
            Event::Directory(it) => {
                let host = it.host.as_deref().unwrap_or_default();
                if it.path.is_absolute() && is_this_machine(host) && pane.folder != it.path {
                    pane.folder.clone_from(&it.path);
                    // Of a shell that never says when something runs, this is all there is.
                    if !pane.rests {
                        self.look_in(SOON[0], cx);
                    }
                }
            }
            Event::Command(mark) => match &mark.step {
                CommandStep::Output { command } => {
                    pane.rests = false;
                    let line = command.as_deref();
                    pane.line = line.map(|line| Line::read(line, &pane.folder, &self.home));
                    for after in SOON {
                        cx.spawn(async move |this, cx| {
                            cx.background_executor().timer(after).await;
                            let _ = this.update(cx, Self::look);
                        })
                        .detach();
                    }
                }
                CommandStep::End { exit_code, .. } => {
                    pane.rests = true;
                    let Some(line) = pane.line.take() else { return };
                    self.ended.push(Ended { pane: id, line, code: *exit_code });
                    self.look(cx);
                }
                CommandStep::Prompt(_) | CommandStep::Input => pane.rests = true,
            },
            _ => {}
        }
    }

    fn look_in(&mut self, after: Duration, cx: &mut Context<Self>) {
        self.next = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(after).await;
            let _ = this.update(cx, Self::look);
        }));
    }

    fn look(&mut self, cx: &mut Context<Self>) {
        if self.looking.is_some() {
            self.again = true;
            return;
        }
        let ended = std::mem::take(&mut self.ended);
        if self.settings.read(cx).is_on("terraform.enabled") {
            let looked = |(id, it): (&EntityId, &Pane)| {
                let root = it.pane.upgrade()?.read(cx).root();
                Some(Looked { pane: *id, root, folder: it.folder.clone(), rests: it.rests })
            };
            let panes: Vec<_> = self.panes.iter().filter_map(looked).collect();
            let seen = self.seen.clone();
            let look = cx.background_executor().spawn(async move {
                seen.lock().unwrap_or_else(PoisonError::into_inner).look(&panes, ended)
            });
            self.looking = Some(cx.spawn(async move |this, cx| {
                let goes_on = look.await;
                let _ = this.update(cx, |this, cx| {
                    this.looking = None;
                    if std::mem::take(&mut this.again) {
                        this.look(cx);
                    } else if goes_on {
                        this.look_in(OFTEN, cx);
                    }
                });
            }));
        } else if !self.panes.is_empty() {
            // Until it is turned on again.
            self.look_in(NONE_FOR, cx);
        }
    }
}

/// What the looks have found so far. Not for the interface's thread.
struct Seen {
    system: Arc<dyn System>,
    session: Session,
    git: Option<Git>,
    home: PathBuf,
    running: HashMap<Id, (EntityId, Typed)>,
    /// They stand for one that is among those, or that is.
    passed: HashSet<Id>,
    /// What was seen in a pane since its line began.
    ran: HashMap<EntityId, Vec<Command>>,
    /// Whether a checkout has any of Terraform's files, and when that was read.
    has: HashMap<PathBuf, (bool, Instant)>,
}

impl Seen {
    /// Looks once, and says whether it is to be looked again without anybody's word.
    fn look(&mut self, panes: &[Looked], ended: Vec<Ended>) -> bool {
        let busy: Vec<_> = panes.iter().filter(|it| !it.rests).collect();
        let is_near = busy.iter().any(|it| self.has_files(&it.folder));
        let says = ended.iter().any(|it| !it.line.writes.is_empty());
        if is_near || says || !self.running.is_empty() {
            self.read(panes, &ended);
        }
        for Ended { pane, line, code } in ended {
            let ran = self.ran.remove(&pane).unwrap_or_default();
            for one in &line.writes {
                if !ran.iter().any(|it| stands_for(one, it)) {
                    self.unseen(one, &line, code);
                }
            }
        }
        is_near || !self.running.is_empty()
    }

    fn read(&mut self, panes: &[Looked], ended: &[Ended]) {
        let (roots, of): (Vec<_>, Vec<_>) =
            panes.iter().filter_map(|it| Some((it.root?, it))).unzip();
        let (mut found, table) = below(&self.system, &roots);
        found.retain(|(_, it, _)| writes_a_state(&it.command));
        self.ran.retain(|pane, _| {
            panes.iter().any(|it| it.pane == *pane) || ended.iter().any(|it| it.pane == *pane)
        });
        let live: HashSet<Id> = found.iter().map(|it| it.0).collect();
        // What the shell says is of the line. That is this one's end only where it is the line:
        // a `make` may fail after an apply went well, and end well after one that failed.
        let code = |pane: EntityId, typed: &Typed| {
            let of = |it: &&Ended| it.pane == pane && it.line.is_alone;
            let line = ended.iter().filter(of).find(|it| match &it.line.writes[..] {
                [one] => !one.is_probable && one.said() == typed.said(),
                _ => false,
            })?;
            line.code
        };
        let gone: Vec<_> = self.running.extract_if(|id, _| !live.contains(id)).collect();
        gone.into_iter().for_each(|(_, (pane, typed))| {
            let code = code(pane, &typed);
            typed.ends(code);
        });
        self.passed.retain(|id| live.contains(id));
        for (id, process, root) in &found {
            let Some(looked) = root.map(|at| of[at]) else { continue };
            if self.running.contains_key(id) || self.passed.contains(id) {
                continue;
            }
            if self.is_anothers(*id, process, &found, &table) {
                self.passed.insert(*id);
                continue;
            }
            let near = || Wrote::near(&looked.folder, &process.command, &self.home);
            let wrote = Wrote::by(process, &self.home).or_else(near);
            let Some(wrote) = wrote else { continue };
            let typed = self.session.typed(&process.command, wrote, SystemTime::now());
            self.running.insert(*id, (looked.pane, typed));
            self.ran.entry(looked.pane).or_default().push(process.command.clone());
        }
    }

    /// A version manager's script has the real one below it, which tells more; what
    /// Terragrunt starts is all its own.
    fn is_anothers(
        &self,
        id: Id,
        process: &Process,
        found: &[(Id, Process, Option<usize>)],
        table: &Table,
    ) -> bool {
        let is_grunt = |it: &Process| it.command.tool == "terragrunt";
        found.iter().filter(|(other, ..)| *other != id).any(|(other, its, _)| {
            let covers = || {
                let typed = self.running.get(other);
                typed.is_some_and(|(_, it)| matches!(it.wrote(), Wrote::Checkout(_)))
            };
            (table.descends(*other, id) && !is_grunt(process))
                || (table.descends(id, *other) && (is_grunt(its) || covers()))
        })
    }

    /// One that was over before anybody saw it: it is all in the past.
    fn unseen(&mut self, command: &Command, line: &Line, code: Option<i32>) {
        let mut all: Vec<Wrote> = Vec::new();
        for folder in &line.folders {
            // What only probably runs one does so where there are roots.
            if command.is_probable && !self.has_files(folder) {
                continue;
            }
            let wrote = Wrote::near(folder, command, &self.home);
            all.extend(wrote.filter(|it| !all.contains(it)));
        }
        let code = code.filter(|_| line.is_alone);
        for wrote in all {
            self.session.typed(command, wrote, line.began).ends(code);
        }
    }

    fn has_files(&mut self, folder: &Path) -> bool {
        let Some((checkout, _)) = checkout_at(folder, &self.home) else { return false };
        let known = self.has.get(checkout.top());
        if let Some((has, _)) = known.filter(|(has, read)| *has || read.elapsed() < NONE_FOR) {
            return *has;
        }
        let said = self.git.as_ref().and_then(|git| {
            let said = git.run(checkout.top(), &LIST, &Cancel::new()).ok()?;
            Some(said.cut || !Listing::read(said.text.as_bytes()).folders.is_empty())
        });
        let walked = || checkout.walk().is_some_and(|it| it.is_cut || !it.folders.is_empty());
        let has = said.unwrap_or_else(walked);
        self.has.insert(checkout.top().to_owned(), (has, Instant::now()));
        has
    }
}

/// Whether `seen` is what `typed` has run: the same, or anything below a `make`.
fn stands_for(typed: &Command, seen: &Command) -> bool {
    typed.is_probable
        || typed.is_unsettled
        || (typed.operation == seen.operation && typed.folder == seen.folder)
}

#[cfg(test)]
mod tests;
