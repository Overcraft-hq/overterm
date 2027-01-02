//! What a server says: its answers, its own questions, what it found, and
//! the files it wants to hear of.

use std::path::Path;
use std::sync::Arc;

use overterm_platform::watch::Item;
use serde_json::{Value, json};

use crate::answer::Fault;
use crate::documents::read_diagnostics;
use crate::line::Out;
use crate::server::{INITIALIZE, Outcome, SHUTDOWN, Server, Stage, State};
use crate::uri;
use crate::watched::{self, Kind, Watched};

/// Files that changed are told in lists of this many, and so many lists wait.
const MOST_FILES: usize = 1_000;
const MOST_LISTS: usize = 50;

impl Server {
    /// A message of the server's; whether to go on reading.
    pub(crate) fn heard(self: &Arc<Self>, run: u64, message: &mut Value) -> bool {
        {
            let state = self.state();
            if state.run != run || state.is_cut {
                return false;
            }
        }
        let id = message["id"].take();
        let method = message["method"].take();
        match (method.as_str(), id.is_null()) {
            (None, false) => self.answered(&id, message),
            (Some(method), false) => {
                let mut reply = self.reply(run, method, &message["params"]);
                reply["jsonrpc"] = "2.0".into();
                reply["id"] = id;
                self.say_now(&reply);
            }
            (Some("textDocument/publishDiagnostics"), true) => self.found(&message["params"]),
            // Its log, its progress: nothing to do.
            _ => {}
        }
        true
    }

    fn answered(&self, id: &Value, message: &mut Value) {
        let Some(id) = id.as_i64() else { return };
        let error = &message["error"];
        let result = match error.is_object() {
            true => Err(Fault::Refused {
                code: error["code"].as_i64().unwrap_or(0),
                message: error["message"].as_str().unwrap_or_default().to_owned(),
            }),
            false => Ok(message["result"].take()),
        };
        let mut state = self.state();
        match id {
            INITIALIZE => state.greeting = Some(result),
            SHUTDOWN => state.has_said_goodbye = true,
            _ => {
                let asked = state.asked.remove(&id);
                let encoding = state.abilities.encoding;
                drop(state);
                if let Some(asked) = asked {
                    asked.question.answer(match result {
                        Ok(value) => Outcome::Said(value, encoding),
                        Err(fault) => Outcome::Fault(fault),
                    });
                }
                return;
            }
        }
        self.notify();
    }

    /// What a server asks of us. Nothing here changes a file or a setting: it
    /// keeps its own. Of what it registers, the watched files count.
    fn reply(self: &Arc<Self>, run: u64, method: &str, params: &Value) -> Value {
        let result = match method {
            "workspace/configuration" => {
                let count = params["items"].as_array().map_or(0, Vec::len);
                Value::Array(vec![Value::Null; count])
            }
            "client/registerCapability" => {
                self.watch_for(run, |watched| watched.register(params, watched::real));
                Value::Null
            }
            "client/unregisterCapability" => {
                self.watch_for(run, |watched| watched.unregister(params));
                Value::Null
            }
            "window/workDoneProgress/create"
            | "window/showMessageRequest"
            | "window/showDocument" => Value::Null,
            "workspace/applyEdit" => json!({"applied": false}),
            "workspace/workspaceFolders" => {
                let name = self.root.file_name().unwrap_or(self.root.as_os_str());
                json!([{"uri": uri::of(&self.root), "name": name.to_string_lossy()}])
            }
            _ => {
                let message = format!("{method} not supported");
                return json!({"error": {"code": -32601, "message": message}});
            }
        };
        json!({"result": result})
    }

    fn watch_for(self: &Arc<Self>, run: u64, change: impl FnOnce(&mut Watched) -> bool) {
        // Only the reader changes it, so the lock isn't held while links are
        // resolved on the disk.
        let mut watched = Watched::clone(&self.state().watched);
        if !change(&mut watched) {
            return;
        }
        let mut state = self.state();
        if state.run != run || state.is_cut {
            return;
        }
        state.watched = Arc::new(watched);
        state.watched_count += 1;
        if state.watched_count == 1 {
            self.thread("watcher", move |server| server.watch(run));
        }
        self.notify();
    }

    fn found(&self, params: &Value) {
        let Some(name) = params["uri"].as_str() else { return };
        let version = params["version"].as_i64().and_then(|version| i32::try_from(version).ok());
        let about = {
            let state = self.state();
            let document = state.texts.get(name).or_else(|| {
                // The same file by another of its names.
                let path = uri::path(name)?;
                let mut texts = state.texts.values();
                texts.find(|text| text.path == path || text.real == path)
            });
            document.and_then(|document| {
                let version = version.unwrap_or(document.sent);
                let text = document.text_of(version)?;
                Some((document.uri.clone(), version, text, state.abilities.encoding))
            })
        };
        let Some((uri, version, text, encoding)) = about else { return };
        let found = read_diagnostics(&params["diagnostics"], &text, encoding);
        let wakes = {
            let mut state = self.state();
            let Some(document) = state.texts.get_mut(&uri) else { return };
            match document.found(version, found) {
                true => document.wakes(),
                false => Vec::new(),
            }
        };
        wakes.iter().for_each(|wake| wake());
    }

    pub(crate) fn files_changed(&self, run: u64, items: &[Item]) {
        let is_on = |state: &State| state.run == run && state.stage == Stage::Running;
        let watched = {
            let state = self.state();
            if !is_on(&state) {
                return;
            }
            state.watched.clone()
        };
        let changes = watched.changes(items, &self.real_root, Path::exists);
        let as_written = |(path, kind): (String, Kind)| {
            (watched.as_written(&path, &self.real_root, &self.written_root), kind)
        };
        let changes: Vec<_> = changes.into_iter().map(as_written).collect();
        if changes.is_empty() {
            return;
        }
        let mut state = self.state();
        if !is_on(&state) {
            return;
        }
        for list in changes.chunks(MOST_FILES) {
            let waiting = state.queue.iter().filter(|out| matches!(out, Out::Watched(_))).count();
            if waiting < MOST_LISTS {
                state.queue.push_back(Out::Watched(list.to_vec()));
            }
        }
        self.pushed(&mut state);
    }
}
