//! What a write asks first on the engine Overterm is connected to: nothing
//! more on a local or remote engine that isn't production; on production a
//! plain question for stop, restart and what makes something new (a pull), the
//! engine's name typed for remove, down, Clean Up and a shell inside a
//! container; nothing at all where its `docker.engines` entry sets `writable:
//! false` — the engine refuses those writes too, whoever asks.

use gpui::{App, Context, Window};
use overterm_docker::engines::{EngineGuard, Gate, Write};
use overterm_window::Confirmation;

use crate::page::DockerPage;
use crate::verbs::Verb;

/// The verbs that only read: what a read-only engine still offers.
const READS: [&str; 12] = [
    "Ask an Agent",
    "Follow Logs",
    "Show ",
    "Copy ",
    "Open in Database",
    "Export",
    "Check for Updates",
    "Stop Checking",
    "Scan",
    "Docker Scout",
    "Vulnerabilities",
    "Follow Log",
];

impl DockerPage {
    /// The engine connected now, as its writes see it.
    pub(crate) fn guard(&self, cx: &App) -> Option<EngineGuard> {
        self.hub.read(cx).guard()
    }

    /// `asks` as `write` has it asked here: the name typed on production
    /// where it must be, production's mark on what it reaches; Err with why
    /// on a read-only engine.
    pub(crate) fn fenced(
        &self,
        write: Write,
        mut asks: Confirmation,
        cx: &App,
    ) -> Result<Confirmation, String> {
        let Some(engine) = self.guard(cx) else { return Ok(asks) };
        match engine.gate(write) {
            Gate::Refused(why) => return Err(why),
            Gate::Typed(name) => {
                asks.typed = Some(name.into());
                asks.is_grave = true;
            }
            Gate::Plain | Gate::None => {}
        }
        if engine.is_production() {
            asks.scope = Some(engine.question_scope().into());
        }
        Ok(asks)
    }

    /// `then` once `write` may go: at once where nothing more is asked, after a
    /// plain question or the name typed on production, never on a read-only
    /// engine. `title`, `detail` and `button` are the question's.
    pub(crate) fn guarded(
        &mut self,
        write: Write,
        (title, detail, button): (String, String, &str),
        then: impl FnOnce(&mut DockerPage, &mut Window, &mut Context<DockerPage>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(engine) = self.guard(cx) else { return then(self, window, cx) };
        match engine.gate(write) {
            Gate::None => then(self, window, cx),
            Gate::Refused(why) => self.refuse_write(why, cx),
            gate => {
                let asks = Confirmation {
                    title: title.into(),
                    scope: Some(engine.question_scope().into()),
                    is_grave: true,
                    lines: vec![detail.into()],
                    typed: match gate {
                        Gate::Typed(name) => Some(name.into()),
                        _ => None,
                    },
                    button: button.to_owned().into(),
                    is_destructive: write != Write::Exec,
                    ..Confirmation::default()
                };
                self.ask(None, asks, then, window, cx);
            }
        }
    }

    /// A container verb through the engine, asked as its class says.
    pub(crate) fn guarded_words(&self, verb: &str, subject: &str, cx: &App) -> (String, String) {
        let name = self.guard(cx).map(|it| it.name).unwrap_or_default();
        (format!("{verb} {subject} on {name}?"), format!("The engine {name} is production."))
    }

    /// A command inside a container: on production its engine's name typed first.
    pub(crate) fn exec_words(&self, what: &str, container: &str, cx: &App) -> (String, String) {
        let name = self.guard(cx).map(|it| it.name).unwrap_or_default();
        (
            format!("{what} in “{container}” on {name}?"),
            format!("It runs inside the container, on the production engine {name}."),
        )
    }

    /// True, and why said, when the engine takes no write: asked before any
    /// sheet or tab.
    pub(crate) fn refused_read_only(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(why) = self.guard(cx).and_then(|it| it.read_only_reason()) else { return false };
        self.refuse_write(why, cx);
        true
    }

    fn refuse_write(&mut self, why: String, cx: &mut Context<Self>) {
        self.problem = Some(why);
        cx.notify();
    }

    /// `verbs` as a read-only engine offers them: every one that writes
    /// greyed with why.
    pub(crate) fn read_only(&self, mut verbs: Vec<Verb>, cx: &App) -> Vec<Verb> {
        let Some(why) = self.guard(cx).and_then(|it| it.read_only_reason()) else { return verbs };
        for verb in &mut verbs {
            let reads = READS.iter().any(|it| verb.title.starts_with(it));
            if !reads && verb.refused.is_none() {
                verb.refused = Some(why.clone());
            }
        }
        verbs
    }
}
