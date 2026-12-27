//! The language server of the pane's file (`overterm-lsp`): when it starts,
//! how it hears of the text, and what is said of it at the foot.

use std::fmt;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui::{App, Context, Task};
use overterm_lsp::{Diagnostic, OpenText, Servers, Status};
use overterm_text::{Rope, Splice};

use crate::pane::EditorPane;

/// Whether a file's language server may start: some of them run what is in
/// the project (`overterm-lsp`, What a server may do).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Permission {
    Given,
    /// The person is still being asked. Whoever asks calls
    /// [`EditorPane::serve`] when they have said yes.
    NotYet,
    Refused,
}

type MayStart = Rc<dyn Fn(&Path, &mut App) -> Permission>;

/// The language servers an app has, as its panes are given them.
#[derive(Clone)]
pub struct Serving {
    servers: Arc<Servers>,
    may_start: MayStart,
}

impl Serving {
    /// A server starts as soon as a file of its language is open.
    pub fn new(servers: Arc<Servers>) -> Self {
        Self { servers, may_start: Rc::new(|_, _| Permission::Given) }
    }

    /// `may_start` is asked first, with the file.
    pub fn asking(mut self, may: impl Fn(&Path, &mut App) -> Permission + 'static) -> Self {
        self.may_start = Rc::new(may);
        self
    }
}

impl fmt::Debug for Serving {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Serving")
    }
}

/// What the pane has of its file's server.
#[derive(Default)]
pub(crate) struct Service {
    pub(crate) server: Option<OpenText>,
    standing: Standing,
    /// Where the text has them now.
    pub(crate) problems: Arc<[Diagnostic]>,
    _hearing: Option<Task<()>>,
}

#[derive(Default)]
enum Standing {
    /// The file has none, or it isn't wanted.
    #[default]
    None,
    NotAllowed,
    Is(Status),
}

impl EditorPane {
    /// With the servers of the app, or without any: what one said goes too.
    pub fn set_servers(&mut self, servers: Option<Serving>, cx: &mut Context<Self>) {
        self.options.servers = servers;
        self.service = Service::default();
        self.serve(cx);
        cx.notify();
    }

    /// Opens the file with its language's server, unless it is, or may not
    /// be. The one place where a server is started: here as the file is
    /// opened and as servers are switched on, and by the owner when what was
    /// [not yet](Permission::NotYet) allowed is.
    pub fn serve(&mut self, cx: &mut Context<Self>) {
        let (Some(serving), Some(file)) = (self.options.servers.clone(), self.document.file())
        else {
            return;
        };
        if self.service._hearing.is_some() || !Servers::knows(file.path()) {
            return;
        }
        let path = file.path().to_owned();
        self.service.standing = match (serving.may_start)(&path, cx) {
            Permission::Given => Standing::Is(Status::Starting),
            Permission::NotYet => Standing::NotAllowed,
            Permission::Refused => Standing::None,
        };
        cx.notify();
        if !matches!(self.service.standing, Standing::Is(_)) {
            return;
        }
        let (told, mut hears) = mpsc::unbounded();
        let text = self.text().clone();
        // It looks at the folders above the file.
        let opened = cx.background_executor().spawn(async move {
            let wake = move || drop(told.unbounded_send(()));
            serving.servers.open(&path, &text, wake)
        });
        self.service._hearing = Some(cx.spawn(async move |pane, cx| {
            let Some(server) = opened.await else { return };
            let kept = pane.update(cx, |pane, cx| {
                // What was typed meanwhile.
                server.changed(&[], pane.text());
                pane.service.server = Some(server);
                pane.hear(cx);
            });
            if kept.is_err() {
                return;
            }
            while hears.next().await.is_some() {
                if pane.update(cx, |pane, cx| pane.hear(cx)).is_err() {
                    return;
                }
            }
        }));
    }

    /// The server has something new to say.
    fn hear(&mut self, cx: &mut Context<Self>) {
        let Some(server) = &self.service.server else { return };
        self.service.problems = server.diagnostics();
        self.service.standing = Standing::Is(server.status());
        cx.notify();
    }

    /// The server hears of an edit; what it said goes with the text.
    pub(crate) fn server_follows(&mut self, splices: &[Splice], text: &Rope) {
        if let Some(server) = &self.service.server {
            server.changed(splices, text);
            self.service.problems = server.diagnostics();
        }
    }

    /// How it stands with the server, in a few words for the foot and in
    /// whole ones for who asks. None where a server has nothing to do with
    /// the file.
    pub(crate) fn server_words(&self) -> Option<(String, String)> {
        let status = match &self.service.standing {
            Standing::None => return None,
            Standing::NotAllowed => {
                let words = "The language server waits to be allowed";
                return Some((words.into(), words.into()));
            }
            Standing::Is(status) => status,
        };
        let server = self.service.server.as_ref();
        let name = server.and_then(OpenText::server_name);
        let called = name.clone().unwrap_or_else(|| "the language server".into());
        Some(match status {
            // It is started again by the next question.
            Status::Off => (name.unwrap_or_default(), format!("{called} isn’t running")),
            Status::Starting => {
                let words = format!("Starting {called}…");
                (words.clone(), words)
            }
            Status::Running => (called.clone(), format!("{called} is running")),
            Status::Missing => {
                let programs = server.map(OpenText::programs).unwrap_or_default();
                let (first, others) = programs.split_first().unwrap_or((&"", &[]));
                let more = if others.is_empty() { "" } else { " and others" };
                (
                    format!("No language server: looked for {first}{more}"),
                    format!("No language server is installed. Looked for {}", programs.join(", ")),
                )
            }
            Status::Failed(why) => {
                let words = format!("{called} stopped: {why}");
                (words.clone(), words)
            }
        })
    }

    /// As if a server had said so.
    #[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
    pub(crate) fn pretend(&mut self, problems: Vec<Diagnostic>) {
        self.service.problems = problems.into();
        self.service.standing = Standing::Is(Status::Running);
    }
}
