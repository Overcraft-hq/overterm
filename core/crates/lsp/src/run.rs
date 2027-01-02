//! One run of a server's program, from finding it to its end.
//!
//! Four threads: one that looks after the run, one that writes, one that
//! reads, and one for its stderr, which would stop the server if nobody read
//! it. A fifth watches files once the server asks for it, as looking at a
//! large folder takes a while on Linux.

use std::io::{BufRead as _, BufReader, PipeReader, PipeWriter, Read as _, Write as _};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use overterm_platform::process::{Child, Command, Exit, Stream};
use overterm_platform::watch::{self, Change, Detail, Watch, Watcher};
use serde_json::{Value, json};

use crate::abilities::{self, Abilities};
use crate::answer::Fault;
use crate::list::server_name;
use crate::server::{End, INITIALIZE, SHUTDOWN, Server, Stage};
use crate::{environment, watched, wire};

/// Of a line of its stderr.
const LINE: u64 = 2 << 10;

impl Server {
    pub(crate) fn mind(self: Arc<Self>, run: u64) {
        let begun = Instant::now();
        let end = self.go(run);
        self.over(end, begun.elapsed());
    }

    fn go(self: &Arc<Self>, run: u64) -> End {
        let mut child = match self.launch() {
            Ok(child) => child,
            Err(end) => return end,
        };
        let (Some(stdin), Some(stdout), Some(stderr)) =
            (child.take_stdin(), child.take_stdout(), child.take_stderr())
        else {
            return End::Died("it has no pipes".to_owned());
        };
        let has_threads = self.thread("writer", move |server| server.write(run, stdin))
            && self.thread("reader", move |server| server.read(run, stdout))
            && self.thread("stderr", move |server| server.listen(run, stderr));
        if !has_threads {
            return End::Died("no thread can be started".to_owned());
        }
        let end = match self.greet() {
            Ok(abilities) => {
                self.begin(abilities);
                self.serve(|| child.is_running())
            }
            Err(end) => end,
        };
        match end {
            End::Quiet if self.state().is_held => {
                self.cut();
                child.close_within(Duration::ZERO);
                End::Quiet
            }
            End::Quiet => {
                self.farewell(&child);
                End::Quiet
            }
            End::Died(why) => {
                // How it ended is known a moment after its pipes are closed.
                let why = match why.is_empty() {
                    true => self.last_words(child.wait_for(Duration::from_millis(500))),
                    false => why,
                };
                self.cut();
                // It, if it hangs, and what it left behind.
                child.close_within(Duration::ZERO);
                End::Died(why)
            }
            missing @ End::Missing => missing,
        }
    }

    fn launch(&self) -> Result<Child, End> {
        let launch = self.host.launch(self.spec).ok_or(End::Missing)?;
        // Looking took a while.
        if self.host.is_over() || self.state().is_held {
            return Err(End::Quiet);
        }
        let died = |error: &dyn std::fmt::Display| End::Died(error.to_string());
        let path = self.host.places.path();
        let (base, scratch) = (&self.host.environment, &self.host.scratch);
        let environment =
            environment::of(self.spec, base, &path, scratch).map_err(|error| died(&error))?;
        let environment = launch.environment(environment);
        self.state().name = Some(server_name(&launch.program, &launch.arguments));
        let command = Command::new(&launch.program, environment)
            .args(&launch.arguments)
            .directory(&self.root)
            .purpose(what_for(&self.root))
            .stdin(Stream::Piped)
            .stdout(Stream::Piped)
            .stderr(Stream::Piped);
        self.host.processes.spawn(command).map_err(|error| died(&error))
    }

    fn greet(&self) -> Result<Abilities, End> {
        let terraform = crate::lock(&self.host.terraform).clone();
        let options = self.spec.options(terraform.as_deref());
        let params = abilities::initialize(&self.root, options);
        let id = INITIALIZE;
        self.say_now(
            &json!({"jsonrpc": "2.0", "id": id, "method": "initialize", "params": params}),
        );
        let limit = Instant::now() + self.host.limits.start;
        let mut state = self.state();
        loop {
            if self.host.is_over() || state.is_to_restart || state.is_held {
                return Err(End::Quiet);
            }
            match state.greeting.take() {
                Some(Ok(greeting)) => return Ok(Abilities::read(&greeting["capabilities"])),
                Some(Err(fault)) => return Err(End::Died(fault.to_string())),
                None if state.is_gone => return Err(End::Died(String::new())),
                None => {}
            }
            let left = limit.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(End::Died(Fault::TimedOut.to_string()));
            }
            state = self.wait(state, Some(left));
        }
    }

    /// In the protocol's order: asked to put its things away, told to end, and
    /// ended.
    fn farewell(&self, child: &Child) {
        let limit = self.host.limits.farewell;
        self.state().stage = Stage::Ending;
        self.say_now(&json!({"jsonrpc": "2.0", "id": SHUTDOWN, "method": "shutdown"}));
        let until = Instant::now() + limit;
        let mut state = self.state();
        while !state.has_said_goodbye && !state.is_gone {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            state = self.wait(state, Some(left));
        }
        drop(state);
        self.say_now(&json!({"jsonrpc": "2.0", "method": "exit"}));
        // And its stdin is closed: some end by that alone.
        self.state().is_last = true;
        self.notify();
        child.wait_for(limit);
        self.cut();
        child.close_within(limit / 2);
        child.wait_for(limit);
    }

    /// The threads of this run have nothing more to do.
    fn cut(&self) {
        self.state().is_cut = true;
        self.notify();
    }

    /// How it ended, with the last thing it said.
    fn last_words(&self, exit: Option<Exit>) -> String {
        // Its stderr may be read a little later than its end is known, and
        // longer than it runs if something it started holds that.
        let until = Instant::now() + Duration::from_millis(250);
        let mut state = self.state();
        while !state.has_said_all {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            state = self.wait(state, Some(left));
        }
        drop(state);
        let how = match exit {
            Some(Exit::Code(code)) => format!("exit code {code}"),
            Some(Exit::Signal(signal)) => format!("signal {signal:?}"),
            _ => "it closed its pipes".to_owned(),
        };
        let log = self.log();
        match log.iter().rfind(|line| !line.trim().is_empty()) {
            Some(line) => format!("{how}: {}", line.trim()),
            None => how,
        }
    }

    fn write(&self, run: u64, mut stdin: PipeWriter) {
        while let Some(message) = self.next(run) {
            if stdin.write_all(&message).is_err() {
                self.gone(run);
                return;
            }
        }
    }

    fn read(self: &Arc<Self>, run: u64, stdout: PipeReader) {
        let mut stdout = BufReader::with_capacity(64 << 10, stdout);
        while let Ok(Some(body)) = wire::read(&mut stdout) {
            // Not JSON, or not a message: the next may be.
            let Ok(mut message) = serde_json::from_slice::<Value>(&body) else { continue };
            if message.is_object() && !self.heard(run, &mut message) {
                return;
            }
        }
        self.gone(run);
    }

    fn gone(&self, run: u64) {
        let mut state = self.state();
        if state.run == run {
            state.is_gone = true;
            drop(state);
            self.notify();
        }
    }

    fn listen(&self, run: u64, stderr: PipeReader) {
        let mut stderr = BufReader::new(stderr);
        let mut line = Vec::new();
        loop {
            line.clear();
            match stderr.by_ref().take(LINE).read_until(b'\n', &mut line) {
                Ok(count) if count > 0 && self.state().run == run => {
                    self.note(String::from_utf8_lossy(&line).trim_end());
                }
                _ => break,
            }
        }
        let mut state = self.state();
        if state.run == run {
            state.has_said_all = true;
            drop(state);
            self.notify();
        }
    }

    /// Watches what the server wants to hear of, for as long as the run is.
    pub(crate) fn watch(self: &Arc<Self>, run: u64) {
        let mut folders: Vec<String> = Vec::new();
        let mut watcher: Option<Watcher> = None;
        let mut seen = 0;
        loop {
            let watched = {
                let mut state = self.state();
                while state.run == run && !state.is_cut && state.watched_count == seen {
                    state = self.wait(state, None);
                }
                if state.run != run || state.is_cut {
                    return;
                }
                seen = state.watched_count;
                state.watched.clone()
            };
            let mut wanted = watched.folders(&self.real_root, &self.host.home);
            wanted.retain(|folder| Path::new(folder).is_dir());
            if wanted == folders {
                continue;
            }
            // The new one first, so that nothing is missed between them.
            let new = self.watcher(run, &wanted);
            drop(std::mem::replace(&mut watcher, new));
            folders = wanted;
        }
    }

    fn watcher(self: &Arc<Self>, run: u64, folders: &[String]) -> Option<Watcher> {
        let (first, others) = folders.split_first()?;
        let watch = others.iter().fold(Watch::new(first, Detail::Files), Watch::and);
        let watch = watch.latency(Duration::from_millis(300)).skipping(watched::may_skip);
        let server = self.clone();
        let tell = move |changes: Vec<Change>| {
            let items: Vec<watch::Item> = changes
                .into_iter()
                .filter_map(|change| match change {
                    Change::Item(item) => Some(item),
                    Change::Unwatched { folder, why } => {
                        server.note(&format!("not watched: {}: {why}", folder.display()));
                        None
                    }
                    // Too many to say which: it isn't told, as in Swift.
                    _ => None,
                })
                .collect();
            server.files_changed(run, &items);
        };
        Watcher::start(watch, tell)
            .map_err(|error| self.note(&format!("its files aren't watched: {error}")))
            .ok()
    }
}
/// For whoever lists what the app started.
fn what_for(root: &Path) -> String {
    match root.file_name() {
        Some(name) => format!("a language server for “{}”", name.display()),
        None => "a language server".to_owned(),
    }
}
