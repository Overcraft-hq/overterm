//! Whether an agent's program is there, said before its tab is opened: by the `PATH` that
//! the person's own shell said, once it was asked. No tab waits for that, and nothing is
//! said of a program while it isn't known.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui::{Context, Task};
use overterm_activity::agent::Agent;
use overterm_agents::finder;
use overterm_platform::process::{Environment, Processes, find_program, login_environment};

use super::Agents;
use super::proposing::{Said, locked};

/// A shell that didn't say, or whose files may say more by now, is asked again after this.
const AGAIN: Duration = Duration::from_secs(60);

/// The person's shell, and what it said.
pub(super) struct Shell {
    processes: Processes,
    program: Option<PathBuf>,
    said: Said,
    asked: Option<Instant>,
}

impl Shell {
    pub(super) fn new(processes: &Processes, said: Said) -> Self {
        Self { processes: processes.clone(), program: None, said, asked: None }
    }

    fn said(&self) -> Option<Environment> {
        locked(&self.said).clone()
    }
}

impl Agents {
    /// Asks the shell that a new tab has. It runs the person's files, so not in an
    /// isolated run: whoever starts the app sees to that.
    pub fn asks_the_shell(&mut self, program: PathBuf, cx: &mut Context<Self>) {
        self.shell.program = Some(program);
        self.asks(cx);
    }

    fn asks(&mut self, cx: &mut Context<Self>) {
        let Some(program) = self.shell.program.clone() else { return };
        if self.shell.asked.is_some_and(|it| it.elapsed() < AGAIN) {
            return;
        }
        self.shell.asked = Some(Instant::now());
        let (processes, starts) = (self.shell.processes.clone(), self.starts.clone());
        let ask = async move { login_environment(&program, &starts.environment, &processes) };
        let asked = cx.background_executor().spawn(ask);
        let hears = cx.spawn(async move |this, cx| {
            let Some(said) = asked.await else { return };
            let _ = this.update(cx, |this, cx| {
                *locked(&this.shell.said) = Some(said);
                // Getting Started's look at the computer waits for it.
                cx.notify();
            });
        });
        hears.detach();
    }

    /// The `PATH` the person's shell said; none before it did, or where it isn't asked.
    pub fn shell_path(&self) -> Option<String> {
        self.shell.said()?.get("PATH")?.to_str().map(str::to_owned)
    }

    /// Finds Claude Code, with what it is to be started with, on a thread that may wait.
    /// `None`: the shell hasn't said yet where it looks, or isn't asked here.
    pub fn claude(&self) -> Option<impl FnOnce() -> Option<(PathBuf, Environment)> + Send + use<>> {
        let (said, starts) = (self.shell.said()?, self.starts.clone());
        Some(move || {
            let path = said.get("PATH")?.to_owned();
            let program = finder::find(Agent::Claude, &path, &starts.home, |folder, name| {
                find_program(name, &Environment::empty().with("PATH", folder))
            });
            Some((program?, said))
        })
    }

    /// Whether the shell doesn't find this agent's program. `None`: it hasn't said yet
    /// where it looks.
    pub fn is_missing(&self, agent: Agent, cx: &mut Context<Self>) -> Option<Task<bool>> {
        let path = self.shell.said()?.get("PATH")?.to_owned();
        let starts = self.starts.clone();
        let look = async move {
            finder::is_missing(agent, &path, &starts.home, |folder, name| {
                find_program(name, &Environment::empty().with("PATH", folder)).is_some()
            })
        };
        let looked = cx.background_executor().spawn(look);
        Some(cx.spawn(async move |this, cx| {
            let is_missing = looked.await;
            if is_missing {
                // It may have been installed since, into a folder that is new to the PATH.
                let _ = this.update(cx, |this, cx| this.asks(cx));
            }
            is_missing
        }))
    }
}
