//! A made-up computer: whatever a test or a measurement needs to have run.
//! Its clock moves when it is told to.

use std::collections::{BTreeMap, HashMap};
use std::net::IpAddr;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use jiff::Timestamp;
use overterm_terraform::running::Selects;

use crate::command::{Masker, RawArguments};
use crate::context::Context;
use crate::meters::{Counters, SleepHold};
use crate::origin::Markers;
use crate::process::{Id, Os, Process, Signing, Status, User, Users};
use crate::signal::{Priority, Signal};
use crate::snapshot::{Demand, Now, Snapshot};
use crate::sockets::{Descriptors, Families, Kind, Protocol, Scan, Socket, SocketReader, TcpState};
use crate::system::control::{Control, Fault, Pinned};
use crate::system::{Arguments, Holds, Identity, Listed, Open, System, Wants};
use crate::usage::Usage;

/// Hides what follows `--password`, `--token` and `-p`, and what a URL has
/// before its `@`. For tests: the app's own masker knows much more.
#[derive(Debug, Clone, Copy, Default)]
pub struct Bullets;

const BULLETS: &str = "••••••";

impl Masker for Bullets {
    fn words(&self, words: &[String]) -> Vec<String> {
        let mut is_secret = false;
        let mask = |word: &String| {
            let was_secret = std::mem::replace(
                &mut is_secret,
                matches!(word.as_str(), "--password" | "--token" | "--api-key"),
            );
            match word.split(' ').map(str::to_owned).collect::<Vec<_>>() {
                _ if was_secret => BULLETS.to_owned(),
                // A line in one word: a shell's `-c`, a title.
                line if line.len() > 1 => self.words(&line).join(" "),
                _ => word.clone(),
            }
        };
        words.iter().map(mask).collect()
    }

    fn text(&self, text: &str) -> String {
        let mask = |word: &str| -> Option<String> {
            let (scheme, rest) = word.split_once("://")?;
            let (user, host) = rest.split_once('@')?;
            let (user, _) = user.split_once(':')?;
            Some(format!("{scheme}://{user}:{BULLETS}@{host}"))
        };
        let words = text.split(' ').map(|word| mask(word).unwrap_or_else(|| word.to_owned()));
        words.collect::<Vec<_>>().join(" ")
    }
}

pub const ME: User = User(501);

/// This process, as the computer has it: a number that no system gives.
pub const OWN: u32 = 1_999_999_999;

/// One of this user's that started `start` microseconds in, waits, and has no
/// terminal.
pub fn process(pid: u32, start: u64, parent: u32) -> Process {
    Process {
        id: Id::new(pid, start),
        parent,
        group: pid,
        terminal: None,
        terminal_group: None,
        users: Users::all(ME),
        status: Status::Alive,
        translated: false,
        traced: false,
        session_leader: false,
        ignores_hang_up: false,
        nice: 0,
        short_name: String::new(),
    }
}

/// One process of a made-up computer, with everything there is to read of it.
#[derive(Debug, Clone)]
pub struct Program {
    pub process: Process,
    pub name: Option<String>,
    pub path: Option<String>,
    pub signing: Option<Signing>,
    /// `None` can't be read.
    pub words: Option<Vec<String>>,
    pub markers: Option<Markers>,
    pub terraform: Option<Selects>,
    pub usage: Option<Usage>,
    pub folder: Option<String>,
    pub sockets: BTreeMap<i32, Socket>,
    /// Open files, by their number.
    pub files: BTreeMap<i32, String>,
    pub responsible: Option<u32>,
    pub session: Option<u32>,
    /// How many programs it was before this one.
    pub image: u32,
}

impl Program {
    /// It started `pid` milliseconds in, is this user's and called `name`.
    pub fn new(pid: u32, parent: u32, name: &str) -> Self {
        let mut process = process(pid, u64::from(pid) * 1_000, parent);
        name.clone_into(&mut process.short_name);
        Self {
            process,
            name: Some(name.to_owned()),
            path: Some(format!("/opt/acme/bin/{name}")),
            signing: Some(Signing { system: false, restricted: false }),
            words: Some(vec![name.to_owned()]),
            markers: Some(Markers::default()),
            terraform: Some(Selects::default()),
            usage: Some(Usage { memory: 4 << 20, threads: 2, ..Usage::default() }),
            folder: None,
            sockets: BTreeMap::new(),
            files: BTreeMap::new(),
            responsible: None,
            session: None,
            image: 0,
        }
    }

    pub fn id(&self) -> Id {
        self.process.id
    }

    pub fn root(mut self) -> Self {
        self.process.users = Users::all(User::ROOT);
        self.words = None;
        self.markers = None;
        self.terraform = None;
        self.usage = None;
        self
    }

    pub fn path(mut self, path: &str) -> Self {
        self.path = Some(path.to_owned());
        self
    }

    pub fn stopped(mut self) -> Self {
        self.process.status = Status::Stopped;
        self
    }

    /// Signed as the system's own.
    pub fn system(mut self) -> Self {
        self.signing = Some(Signing { system: true, restricted: false });
        self
    }

    pub fn words(mut self, line: &str) -> Self {
        self.words = Some(line.split(' ').map(str::to_owned).collect());
        self
    }

    /// On `terminal`, with its keyboard.
    pub fn on(mut self, terminal: u64) -> Self {
        self.process.terminal = Some(terminal);
        self.process.terminal_group = Some(self.process.group);
        self
    }

    pub fn group(mut self, group: u32) -> Self {
        if self.process.terminal_group == Some(self.process.group) {
            self.process.terminal_group = Some(group);
        }
        self.process.group = group;
        self
    }

    pub fn nohup(mut self) -> Self {
        self.process.ignores_hang_up = true;
        self
    }

    /// `group` has its terminal's keyboard, not its own.
    pub fn while_in_foreground(mut self, group: u32) -> Self {
        self.process.terminal_group = Some(group);
        self
    }

    pub fn leads_session(mut self) -> Self {
        self.process.session_leader = true;
        self
    }

    pub fn tag(mut self, tag: &str) -> Self {
        self.markers.get_or_insert_default().tab = Some(tag.to_owned());
        self
    }

    pub fn run(mut self, run: &str) -> Self {
        self.markers.get_or_insert_default().run = Some(run.to_owned());
        self
    }

    /// Its environment has a `TF_WORKSPACE`.
    pub fn workspace(mut self, name: &str) -> Self {
        self.terraform.get_or_insert_default().workspace = Some(name.to_owned());
        self
    }

    pub fn folder(mut self, folder: &str) -> Self {
        self.folder = Some(folder.to_owned());
        self
    }

    pub fn responsible(mut self, pid: u32) -> Self {
        self.responsible = Some(pid);
        self
    }

    pub fn opens(mut self, path: &str) -> Self {
        let number = 100 + self.files.len() as i32;
        self.files.insert(number, path.to_owned());
        self
    }

    pub fn memory(mut self, bytes: u64) -> Self {
        self.usage.get_or_insert_default().memory = bytes;
        self
    }

    pub fn socket(mut self, socket: Socket) -> Self {
        let descriptor = 3 + self.sockets.len() as i32;
        self.sockets.insert(descriptor, Socket { descriptor: Some(descriptor), ..socket });
        self
    }

    /// Listens on TCP.
    pub fn listens(self, address: &str, port: u16) -> Self {
        self.socket(listener(address, port))
    }
}

fn address(text: &str) -> IpAddr {
    text.parse().unwrap_or(IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED))
}

fn families(address: IpAddr) -> Families {
    if address.is_ipv4() { Families::V4 } else { Families::V6 }
}

pub fn listener(text: &str, port: u16) -> Socket {
    let address = address(text);
    Socket::listening(address, port, families(address))
}

pub fn udp(text: &str, port: u16) -> Socket {
    let address = address(text);
    Socket {
        families: families(address),
        local: Some(address),
        local_port: port,
        ..Socket::new(Kind::Ip(Protocol::Udp))
    }
}

pub fn connection(local: (&str, u16), remote: (&str, u16)) -> Socket {
    Socket {
        remote: Some(address(remote.0)),
        remote_port: remote.1,
        state: Some(TcpState::Established),
        ..listener(local.0, local.1)
    }
}

struct State {
    os: Os,
    now: Now,
    programs: BTreeMap<u32, Program>,
    counters: Option<Counters>,
    awake: Option<HashMap<u32, SleepHold>>,
    /// How often each call was made.
    asked: HashMap<&'static str, usize>,
    /// How long a call takes.
    takes: HashMap<&'static str, Duration>,
    /// No folder is told until this is over.
    holds_folders: bool,
    /// What happens just before a call.
    before: HashMap<&'static str, Change>,
    /// No handle is given on a process.
    refuses_handles: bool,
    /// Its processes aren't listed.
    refuses_list: bool,
    /// Whoever is asked to end does.
    ends_when_asked: bool,
    /// Apps by their pid, with the file that they are known by.
    apps: HashMap<u32, String>,
    done: Vec<Done>,
}

type Change = Box<dyn FnOnce(&Computer) + Send>;

/// What was done to a made-up process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Done {
    /// By a handle on it.
    Sent(u32, Signal),
    /// By its number alone.
    SentByNumber(u32, Signal),
    SentToGroup(u32, Signal),
    AskedToQuit(u32, bool),
    Prioritized(u32, Priority),
}

/// Clones are the same computer.
#[derive(Clone)]
pub struct Computer(Arc<Mutex<State>>);

impl Computer {
    pub fn new(os: Os) -> Self {
        let now = Now {
            clock: 1_000_000_000,
            uptime: 3_600_000_000_000,
            continuous: 7_200_000_000_000,
            wall: Timestamp::constant(1_767_225_600, 0),
        };
        Self(Arc::new(Mutex::new(State {
            os,
            now,
            programs: BTreeMap::new(),
            counters: None,
            awake: None,
            asked: HashMap::new(),
            takes: HashMap::new(),
            holds_folders: false,
            before: HashMap::new(),
            refuses_handles: false,
            refuses_list: false,
            ends_when_asked: false,
            apps: HashMap::new(),
            done: Vec::new(),
        })))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn ask(&self, call: &'static str) -> MutexGuard<'_, State> {
        let mut state = self.state();
        if let Some(change) = state.before.remove(call) {
            drop(state);
            change(self);
            state = self.state();
        }
        *state.asked.entry(call).or_default() += 1;
        if let Some(takes) = state.takes.get(call).copied() {
            state.now.uptime += takes.as_nanos() as u64;
        }
        state
    }

    pub fn add(&self, program: Program) -> Id {
        let id = program.id();
        self.state().programs.insert(id.pid, program);
        id
    }

    pub fn remove(&self, pid: u32) {
        self.state().programs.remove(&pid);
    }

    pub fn update(&self, pid: u32, change: impl FnOnce(&mut Program)) {
        change(self.state().programs.get_mut(&pid).expect("there is such a process"));
    }

    /// It has used the processor for that long more.
    pub fn work(&self, pid: u32, time: Duration) {
        self.update(pid, |program| {
            program.usage.get_or_insert_default().cpu += time.as_nanos() as u64;
        });
    }

    pub fn advance(&self, by: Duration) {
        self.sleep(by);
        self.state().now.uptime += by.as_nanos() as u64;
    }

    /// The computer sleeps: not every clock goes on.
    pub fn sleep(&self, by: Duration) {
        let mut state = self.state();
        state.now.clock += by.as_micros() as u64;
        state.now.continuous += by.as_nanos() as u64;
        state.now.wall += by;
    }

    pub fn set_counters(&self, counters: Counters) {
        self.state().counters = Some(counters);
    }

    pub fn set_awake(&self, awake: HashMap<u32, SleepHold>) {
        self.state().awake = Some(awake);
    }

    /// Every such call takes this long.
    pub fn set_takes(&self, call: &'static str, takes: Duration) {
        self.state().takes.insert(call, takes);
    }

    /// The disk that the folders are on doesn't answer.
    pub fn hold_folders(&self, holds: bool) {
        self.state().holds_folders = holds;
    }

    /// Something that happens just before the next such call.
    pub fn before(&self, call: &'static str, change: impl FnOnce(&Self) + Send + 'static) {
        self.state().before.insert(call, Box::new(change));
    }

    /// It becomes another program.
    pub fn replace(&self, pid: u32, name: &str) {
        self.update(pid, |program| {
            program.image += 1;
            program.name = Some(name.to_owned());
            program.path = Some(format!("/opt/acme/bin/{name}"));
            name.clone_into(&mut program.process.short_name);
        });
    }

    pub fn refuse_handles(&self, refuses: bool) {
        self.state().refuses_handles = refuses;
    }

    pub fn refuse_list(&self, refuses: bool) {
        self.state().refuses_list = refuses;
    }

    pub fn end_when_asked(&self, ends: bool) {
        self.state().ends_when_asked = ends;
    }

    /// It is an app that can be asked to quit, known by `path`.
    pub fn set_app(&self, pid: u32, path: &str) {
        self.state().apps.insert(pid, path.to_owned());
    }

    /// What was done since this was last asked.
    pub fn done(&self) -> Vec<Done> {
        std::mem::take(&mut self.state().done)
    }

    /// How often `call` was made since this was last asked.
    pub fn asked(&self, call: &str) -> usize {
        self.state().asked.remove(call).unwrap_or(0)
    }

    fn with<T>(&self, call: &'static str, id: Id, read: impl FnOnce(&Program) -> T) -> Option<T> {
        let state = self.ask(call);
        state.programs.get(&id.pid).filter(|program| program.id() == id).map(read)
    }
}

impl System for Computer {
    fn os(&self) -> Os {
        self.state().os
    }

    fn user(&self) -> User {
        ME
    }

    fn now(&self) -> Now {
        self.state().now
    }

    fn processes(&self) -> Option<Vec<Listed>> {
        let state = self.ask("processes");
        let listed = |program: &Program| Listed { process: program.process.clone(), usage: None };
        (!state.refuses_list).then(|| state.programs.values().map(listed).collect())
    }

    fn process(&self, pid: u32) -> Option<Process> {
        self.ask("process").programs.get(&pid).map(|program| program.process.clone())
    }

    fn usage(&self, id: Id, _: Option<&Usage>) -> Option<Usage> {
        let time = self.now().uptime;
        self.with("usage", id, |program| program.usage.map(|usage| Usage { time, ..usage }))?
    }

    fn identity(&self, id: Id) -> Identity {
        self.with("identity", id, |program| Identity {
            name: program.name.clone(),
            path: program.path.clone(),
            signing: program.signing,
        })
        .unwrap_or_default()
    }

    fn arguments(&self, id: Id, wants: Wants) -> Arguments {
        self.with("arguments", id, |program| Arguments {
            command: program.words.clone().filter(|_| wants.command).map(RawArguments::new),
            markers: program.markers.clone().filter(|_| wants.markers),
            terraform: program.terraform.clone().filter(|_| wants.terraform),
        })
        .unwrap_or_default()
    }

    fn computer(&self) -> usize {
        Arc::as_ptr(&self.0).addr()
    }

    fn folder(&self, id: Id) -> Option<String> {
        drop(self.ask("asked for a folder"));
        while self.state().holds_folders {
            std::thread::sleep(Duration::from_millis(1));
        }
        self.with("folder", id, |program| program.folder.clone())?
    }

    fn open(&self, id: Id, _ends: bool) -> Option<Vec<Open>> {
        self.with("open", id, |program| {
            let files = program.files.keys().map(|number| (*number, Holds::File));
            let sockets = program.sockets.iter();
            let sockets = sockets
                .map(|(number, socket)| (*number, Holds::Socket(Some(Box::new(socket.clone())))));
            let mut open: Vec<Open> = files
                .chain(sockets)
                .chain([(0, Holds::Other("pipe".to_owned()))])
                .map(|(number, holds)| Open { number, holds })
                .collect();
            open.sort_by_key(|open| open.number);
            open
        })
    }

    fn open_path(&self, id: Id, number: i32) -> Option<String> {
        drop(self.ask("asked for a path"));
        while self.state().holds_folders {
            std::thread::sleep(Duration::from_millis(1));
        }
        self.with("path", id, |program| program.files.get(&number).cloned())?
    }

    fn sockets(&self) -> Box<dyn SocketReader> {
        Box::new(Scan::new(self.clone()))
    }

    fn is_taken(&self, port: u16, protocol: Protocol) -> Option<bool> {
        let state = self.ask("is taken");
        let mut sockets = state.programs.values().flat_map(|program| program.sockets.values());
        Some(sockets.any(|socket| {
            socket.local_port == port
                && match protocol {
                    Protocol::Tcp => socket.is_listening(),
                    Protocol::Udp => socket.is_bound_udp(),
                }
        }))
    }

    fn counters(&self) -> Option<Counters> {
        self.ask("counters").counters.clone()
    }

    fn responsible(&self, id: Id) -> Option<u32> {
        self.with("responsible", id, |program| program.responsible.unwrap_or(id.pid))
    }

    fn awake(&self) -> Option<HashMap<u32, SleepHold>> {
        self.ask("awake").awake.clone()
    }

    fn terminal_name(&self, terminal: u64) -> Option<String> {
        Some(format!("ttys{terminal:03}"))
    }

    fn user_name(&self, user: User) -> Option<String> {
        Some(if user == User::ROOT { "root".to_owned() } else { format!("user {}", user.0) })
    }
}

impl State {
    fn end(&mut self, pid: u32) {
        self.programs.remove(&pid);
        for program in self.programs.values_mut().filter(|one| one.process.parent == pid) {
            program.process.parent = 1;
        }
    }

    fn take(&mut self, pid: u32, signal: Signal) {
        let Some(program) = self.programs.get_mut(&pid) else { return };
        match signal {
            Signal::Stop => program.process.status = Status::Stopped,
            Signal::Continue => program.process.status = Status::Alive,
            Signal::Kill => self.end(pid),
            _ if self.ends_when_asked => self.end(pid),
            _ => {}
        }
    }
}

impl Control for Computer {
    fn own(&self) -> u32 {
        OWN
    }

    fn pin(&self, pid: u32) -> Option<Box<dyn Pinned + '_>> {
        let state = self.ask("pin");
        let program = state.programs.get(&pid).filter(|_| !state.refuses_handles)?;
        Some(Box::new(Handle { computer: self, id: program.id(), image: program.image }))
    }

    fn send(&self, pid: u32, signal: Signal) -> Result<(), Fault> {
        let mut state = self.ask("send");
        if !state.programs.contains_key(&pid) {
            return Err(Fault::Gone);
        }
        state.done.push(Done::SentByNumber(pid, signal));
        state.take(pid, signal);
        Ok(())
    }

    fn send_to_group(&self, group: u32, signal: Signal) -> Result<(), Fault> {
        let mut state = self.ask("send to a group");
        let members = state.programs.values().filter(|one| one.process.group == group);
        let members: Vec<u32> = members.map(|one| one.id().pid).collect();
        state.done.push(Done::SentToGroup(group, signal));
        for pid in members {
            state.take(pid, signal);
        }
        Ok(())
    }

    fn session(&self, pid: u32) -> Option<u32> {
        self.state().programs.get(&pid)?.session
    }

    fn own_group(&self) -> Option<u32> {
        None
    }

    fn set_priority(&self, pid: u32, priority: Priority) -> Result<(), Fault> {
        let mut state = self.ask("set a priority");
        let program = state.programs.get_mut(&pid).ok_or(Fault::Gone)?;
        if let Priority::Nice(nice) = priority {
            program.process.nice = nice;
        }
        state.done.push(Done::Prioritized(pid, priority));
        Ok(())
    }

    fn quit(&self, pid: u32, path: &str, force: bool) -> bool {
        let mut state = self.ask("quit");
        let is_it = state.apps.get(&pid).is_some_and(|app| app == path)
            && state.programs.get(&pid).is_some_and(|one| one.path.as_deref() == Some(path));
        if is_it {
            state.done.push(Done::AskedToQuit(pid, force));
            if force || state.ends_when_asked {
                state.end(pid);
            }
        }
        is_it
    }
}

struct Handle<'a> {
    computer: &'a Computer,
    id: Id,
    image: u32,
}

impl Pinned for Handle<'_> {
    fn path(&self) -> Option<String> {
        let state = self.computer.ask("path by handle");
        let program = state.programs.get(&self.id.pid)?;
        let is_same = program.id() == self.id && program.image == self.image;
        program.path.clone().filter(|_| is_same)
    }

    fn send(&self, signal: Signal) -> Result<(), Fault> {
        let mut state = self.computer.ask("send by handle");
        let program = state.programs.get(&self.id.pid).ok_or(Fault::Gone)?;
        if program.id() != self.id || program.image != self.image {
            return Err(Fault::Gone);
        }
        state.done.push(Done::Sent(self.id.pid, signal));
        state.take(self.id.pid, signal);
        Ok(())
    }

    fn is_same(&self) -> Option<bool> {
        let state = self.computer.state();
        let program = state.programs.get(&self.id.pid).filter(|one| one.id() == self.id)?;
        Some(program.image == self.image && !program.process.is_zombie())
    }
}

impl Descriptors for Computer {
    fn list(&self, id: Id) -> Option<(usize, Vec<i32>)> {
        let state = self.ask("descriptors");
        let program = state.programs.get(&id.pid).filter(|program| program.id() == id)?;
        program.usage?;
        // Its three standard ones aren't sockets.
        Some((3 + program.sockets.len(), program.sockets.keys().copied().collect()))
    }

    fn socket(&self, pid: u32, descriptor: i32) -> Option<Socket> {
        self.ask("socket").programs.get(&pid)?.sockets.get(&descriptor).cloned()
    }
}

/// Reads a made-up computer as the app reads the real one, one reading at a
/// time.
pub struct Readings(crate::reader::Reader);

impl Readings {
    pub fn of(computer: &Computer) -> Self {
        let (system, masker) = (Arc::new(computer.clone()), Arc::new(Bullets));
        Self(crate::reader::Reader::new(system, masker, crate::reader::Limits::default()))
    }

    #[cfg(test)]
    pub(crate) fn within(computer: &Computer, limits: crate::reader::Limits) -> Self {
        let (system, masker) = (Arc::new(computer.clone()), Arc::new(Bullets));
        Self(crate::reader::Reader::new(system, masker, limits))
    }

    pub fn next(&mut self, demand: &Demand, context: &Context) -> Snapshot {
        self.0.read(demand, context, false).expect("a made-up computer lists its processes")
    }

    pub fn everything(&mut self, context: &Context) -> Snapshot {
        self.next(&Demand::everything(), context)
    }

    #[cfg(test)]
    pub fn wait_for_folders(&self) {
        while !self.0.has_folders() {
            std::thread::yield_now();
        }
    }

    /// Somebody waits for it.
    #[cfg(test)]
    pub fn look_up(&mut self, demand: &Demand, context: &Context) -> Snapshot {
        self.0.read(demand, context, true).expect("a made-up computer lists its processes")
    }

    /// With the folders too, which a reading doesn't wait for.
    #[cfg(test)]
    pub fn settled(&mut self, demand: &Demand, context: &Context) -> Snapshot {
        self.next(demand, context);
        self.wait_for_folders();
        self.next(demand, context)
    }
}

/// Overterm (1000) with one pane, `pane-a` of the tab “web”: a login (1100)
/// and its shell (1101) on terminal 3.
#[cfg(test)]
pub fn one_pane(os: Os) -> (Computer, Context) {
    use crate::context::{Pane, Tab, TabId, Title};

    let computer = Computer::new(os);
    computer.add(Program::new(1, 0, "init").root());
    computer.add(Program::new(1_000, 1, "Overterm"));
    let login = computer.add(Program::new(1_100, 1_000, "login").root().on(3));
    computer.add(Program::new(1_101, 1_100, "zsh").on(3));
    let mut context = Context::new(1_000);
    context.tabs.push(Tab::new(TabId(1), Title::masked("web", &Bullets)));
    let (tag, tab) = ("pane-a".into(), TabId(1));
    context.panes.push(Pane { tag, tab, root: Some(login), terminal: Some(3) });
    (computer, context)
}
