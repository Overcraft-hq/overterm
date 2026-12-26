//! What waits to be written to a server, and how it is said.
//!
//! In one line: a server handles one message after another, so a question put
//! after a change is of the changed text. The messages are made by the thread
//! that writes them, as a large text takes a while.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use overterm_text::Rope;
use serde_json::{Value, json};

use crate::abilities::{Abilities, Sync};
use crate::answer::Fault;
use crate::server::{Outcome, Question, Server, Stage, State};
use crate::sync::{self, Step};
use crate::watched::{self, Kind};
use crate::{uri, wire};

pub(crate) enum Out {
    /// As it is.
    Said(Value),
    Open {
        uri: Arc<str>,
        language: &'static str,
        version: i32,
        text: Rope,
    },
    Change(Change),
    Save {
        uri: Arc<str>,
        text: Option<Rope>,
    },
    Close {
        uri: Arc<str>,
    },
    Ask(i64),
    Watched(Vec<(String, Kind)>),
}

pub(crate) struct Change {
    uri: Arc<str>,
    before: Rope,
    /// Nothing: the whole text.
    steps: Option<Vec<Step>>,
    after: Rope,
    version: i32,
    due: Instant,
}

/// More than these is more to say than the whole text.
const MOST_STEPS: usize = 256;
/// One that takes the whole text each time gets it when the typing pauses.
const PAUSE: Duration = Duration::from_millis(250);
/// What may wait for a server that doesn't take it.
const MOST_WAITING: usize = 10_000;
const MOST_REPLIES: usize = 16 << 20;

/// What the writer is to do.
enum Next {
    Ready(Vec<u8>),
    Out(Out),
    Asked(i64, Value),
    Impossible(Box<dyn Question>),
}

pub(crate) fn cancel(id: i64) -> Value {
    json!({"jsonrpc": "2.0", "method": "$/cancelRequest", "params": {"id": id}})
}

impl Server {
    /// Puts in line what the server is to hear of a text that is new or
    /// changed: nothing before it runs, when it is told of all of them.
    pub(crate) fn tell(
        &self,
        state: &mut State,
        uri: &Arc<str>,
        change: Option<(Rope, Option<Vec<Step>>)>,
    ) {
        let State { stage, texts, queue, abilities, .. } = state;
        let Some(document) = texts.get_mut(uri).filter(|_| *stage == Stage::Running) else {
            return;
        };
        let was_told = document.is_told;
        document.is_told = document.is_fit();
        match (was_told, document.is_told) {
            (false, false) => return,
            (true, false) => queue.push_back(Out::Close { uri: uri.clone() }),
            (false, true) => queue.push_back(Out::Open {
                uri: uri.clone(),
                language: document.language,
                version: document.version,
                text: document.text.clone(),
            }),
            (true, true) => {
                let Some((before, steps)) = change else { return };
                let (after, version) = (document.text.clone(), document.version);
                if let Some(Out::Change(last)) = queue.back_mut()
                    && last.uri == *uri
                {
                    last.steps = last.steps.take().zip(steps).and_then(|(mut all, more)| {
                        all.extend(more);
                        (all.len() <= MOST_STEPS).then_some(all)
                    });
                    (last.after, last.version) = (after, version);
                } else {
                    let pause = if abilities.sync == Sync::Whole { PAUSE } else { Duration::ZERO };
                    let due = Instant::now() + pause;
                    let uri = uri.clone();
                    queue.push_back(Out::Change(Change {
                        uri,
                        before,
                        steps,
                        after,
                        version,
                        due,
                    }));
                }
            }
        }
        self.pushed(state);
    }

    /// To be called after anything was put in line.
    pub(crate) fn pushed(&self, state: &mut State) {
        if state.queue.len() > MOST_WAITING || state.urgent_bytes > MOST_REPLIES {
            state.fault.get_or_insert_with(|| "it doesn't take what it is told".to_owned());
            self.notify();
        }
        self.notify_writer();
    }

    /// The next message, once there is one to write; nothing at the end.
    pub(crate) fn next(&self, run: u64) -> Option<Vec<u8>> {
        loop {
            let (out, abilities) = self.next_out(run)?;
            let (id, message) = match out {
                Next::Ready(bytes) => return Some(bytes),
                Next::Impossible(question) => {
                    question.answer(Outcome::Impossible);
                    continue;
                }
                Next::Out(out) => (None, self.message(out, &abilities)),
                Next::Asked(id, message) => (Some(id), Some(message)),
            };
            // Made without the lock, as a large text takes a while.
            match message.map(|message| serde_json::to_vec(&message)) {
                Some(Ok(bytes)) => return Some(wire::frame(&bytes)),
                Some(Err(_)) => {
                    let asked = id.and_then(|id| self.state().asked.remove(&id));
                    if let Some(asked) = asked {
                        asked.question.answer(Outcome::Fault(Fault::Unreadable));
                    }
                }
                None => {}
            }
        }
    }

    fn next_out(&self, run: u64) -> Option<(Next, Abilities)> {
        let mut state = self.state();
        loop {
            if state.run != run || state.is_cut {
                return None;
            }
            state.writing_since = None;
            if let Some(message) = state.urgent.pop_front() {
                state.urgent_bytes -= message.len();
                state.writing_since = Some(Instant::now());
                return Some((Next::Ready(message), Abilities::default()));
            }
            if state.is_last {
                return None;
            }
            let now = Instant::now();
            // What is after it can't wait, so neither can it.
            let due = match state.queue.front() {
                Some(Out::Change(change)) if state.queue.len() == 1 => Some(change.due),
                Some(_) => Some(now),
                None => None,
            };
            let most = match due {
                Some(due) if due <= now => {
                    if let Some(next) = self.take_next(&mut state) {
                        state.writing_since = Some(now);
                        return Some((next, state.abilities.clone()));
                    }
                    continue;
                }
                Some(due) => Some(due - now),
                None => None,
            };
            state = self.wait_for_work(state, most);
        }
    }

    fn take_next(&self, state: &mut State) -> Option<Next> {
        let State { queue, asked, texts, abilities, .. } = state;
        let out = queue.pop_front()?;
        match &out {
            Out::Open { uri, version, .. } | Out::Change(Change { uri, version, .. }) => {
                if let Some(document) = texts.get_mut(uri) {
                    document.sent = *version;
                }
            }
            Out::Ask(id) => {
                let id = *id;
                // Taken back, or too late.
                let one = asked.get_mut(&id)?;
                let is_told = texts.get(&one.uri).is_some_and(|document| document.is_told);
                if !is_told || !one.question.is_possible(abilities) {
                    return asked.remove(&id).map(|asked| Next::Impossible(asked.question));
                }
                one.is_written = true;
                let (method, params) =
                    (one.question.method(), one.question.params(abilities, texts));
                let message =
                    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
                return Some(Next::Asked(id, message));
            }
            _ => {}
        }
        Some(Next::Out(out))
    }

    fn message(&self, out: Out, abilities: &Abilities) -> Option<Value> {
        let (method, params) = match out {
            Out::Said(message) => return Some(message),
            Out::Open { uri, language, version, text } if abilities.opens => {
                let text = text.to_string();
                let document =
                    json!({"uri": &*uri, "languageId": language, "version": version, "text": text});
                ("textDocument/didOpen", json!({"textDocument": document}))
            }
            Out::Close { uri } if abilities.opens => {
                ("textDocument/didClose", json!({"textDocument": {"uri": &*uri}}))
            }
            Out::Change(change) if abilities.sync != Sync::Nothing => {
                let steps = change.steps.filter(|_| abilities.sync == Sync::Changes);
                let changes = steps
                    .and_then(|steps| sync::changes(&change.before, &steps, abilities.encoding))
                    .unwrap_or_else(|| sync::whole(&change.after));
                let document = json!({"uri": &*change.uri, "version": change.version});
                let params = json!({"textDocument": document, "contentChanges": changes});
                ("textDocument/didChange", params)
            }
            Out::Save { uri, text } => {
                let mut params = json!({"textDocument": {"uri": &*uri}});
                if let Some(text) = text {
                    params["text"] = text.to_string().into();
                }
                ("textDocument/didSave", params)
            }
            Out::Watched(files) => {
                let changes = files.iter().filter_map(|(path, kind)| {
                    Some(json!({"uri": uri::of(Path::new(path))?, "type": *kind as u8}))
                });
                (watched::METHOD, json!({"changes": changes.collect::<Vec<_>>()}))
            }
            Out::Open { .. } | Out::Close { .. } | Out::Change(_) | Out::Ask(_) => return None,
        };
        Some(json!({"jsonrpc": "2.0", "method": method, "params": params}))
    }

    pub(crate) fn say_now(&self, message: &Value) {
        let frame = wire::frame(message.to_string().as_bytes());
        let mut state = self.state();
        state.urgent_bytes += frame.len();
        state.urgent.push_back(frame);
        self.pushed(&mut state);
    }
}
