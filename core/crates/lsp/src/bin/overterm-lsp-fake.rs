//! A language server for the tests, as good or as bad as its arguments say.
//!
//! It keeps the texts it is told of and shows them: `hover` answers with the
//! whole text, and each `bad` in one is a warning, each `worst` an error and
//! each `faint` a hint. It reads and counts by itself, with nothing of the
//! client's code.
//!
//! - `log=FILE`: how it was started, then each message it gets, a line each
//! - `answers=FILE`: `{method: result}`, for what isn't made here;
//!   `{method: {"error": …}}` too
//! - `can=JSON`: its `capabilities`, instead of all it can do
//! - `utf8`, `whole`: columns in bytes, the whole text at each change
//! - `asks`: requests of its own once it is told `initialized`
//! - `watch=JSON`: registers these watchers then
//! - `mute`: no answer to `initialize`; `silent=METHOD`: none to that
//! - `die=METHOD`: exits when it gets one; `once=FILE`: not if that is there
//! - `deaf`: reads nothing after `initialized`
//! - `stubborn`: doesn't end when it is told to
//! - `child=FILE`: starts a program that holds its pipes; its pid goes there
//! - `noise`: prints what isn't the protocol's
//! - `huge`: a message larger than any that is taken before each `hover`
//! - `flood`: requests without end, once it is told `initialized`
//! - `quick`: answers a change with a diagnostic and doesn't make it
//!
//! Another crate's tests have no path to this program: they take this file as
//! a module and start themselves again as it.

use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::{self, BufRead as _, Read as _, Write as _};
use std::process::{Command, exit};
use std::thread::sleep;
use std::time::Duration;

use serde_json::{Value, json};

struct Server {
    arguments: Vec<String>,
    texts: HashMap<String, String>,
    answers: Value,
}

pub(crate) fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if arguments.first().is_some_and(|first| first == "sleep") {
        sleep(Duration::from_secs(120));
        return;
    }
    let read = |path: &str| serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    let mut server = Server { arguments, texts: HashMap::new(), answers: Value::Null };
    server.answers = server.value("answers").map(read).unwrap_or_default();
    let names: Vec<_> =
        std::env::vars_os().map(|(name, _)| name.to_string_lossy().into_owned()).collect();
    server.log(&json!({
        "started": std::process::id(),
        "folder": std::env::current_dir().unwrap(),
        "environment": names,
        "home": std::env::var("HOME").ok(),
    }));
    if let Some(path) = server.value("child") {
        let mut child = Command::new(std::env::current_exe().unwrap());
        let mut child = child.arg("sleep").spawn().unwrap();
        fs::write(path, child.id().to_string()).unwrap();
        std::thread::spawn(move || child.wait());
    }
    eprintln!("fake: here I am");
    if server.has("noise") {
        print!("Reading the configuration…\nfake 1.0\r\n\r\n");
    }
    while let Some(message) = read_message() {
        server.handle(&message);
    }
    if server.has("stubborn") {
        sleep(Duration::from_secs(120));
    }
}

fn read_message() -> Option<Value> {
    let mut stdin = io::stdin().lock();
    let mut length = 0;
    loop {
        let mut line = String::new();
        if stdin.read_line(&mut line).ok()? == 0 {
            return None;
        }
        if line == "\r\n" {
            break;
        }
        if let Some(value) = line.strip_prefix("Content-Length: ") {
            length = value.trim().parse().unwrap();
        }
    }
    let mut body = vec![0; length];
    stdin.read_exact(&mut body).ok()?;
    Some(serde_json::from_slice(&body).unwrap())
}

fn send(message: &Value) {
    let body = message.to_string();
    let mut stdout = io::stdout().lock();
    let _ = write!(stdout, "Content-Length: {}\r\n\r\n{body}", body.len());
    let _ = stdout.flush();
}

impl Server {
    fn has(&self, name: &str) -> bool {
        self.arguments.iter().any(|argument| argument == name)
    }

    fn value(&self, name: &str) -> Option<&str> {
        let mut arguments = self.arguments.iter();
        arguments.find_map(|argument| argument.strip_prefix(name)?.strip_prefix('='))
    }

    fn log(&self, message: &Value) {
        let Some(path) = self.value("log") else { return };
        let mut file = OpenOptions::new().append(true).create(true).open(path).unwrap();
        file.write_all(format!("{message}\n").as_bytes()).unwrap();
    }

    fn handle(&mut self, message: &Value) {
        self.log(message);
        let method = message["method"].as_str().unwrap_or_default();
        if self.value("die") == Some(method)
            && self.value("once").is_none_or(|path| !fs::exists(path).unwrap())
        {
            if let Some(path) = self.value("once") {
                fs::write(path, "").unwrap();
            }
            eprintln!("fake: I can't go on");
            exit(3);
        }
        let params = &message["params"];
        match (method, &message["id"]) {
            ("initialize", _) if self.has("mute") => {}
            ("initialized", _) => self.greeted(),
            ("exit", _) if !self.has("stubborn") => exit(0),
            ("textDocument/didOpen", _) => {
                let document = &params["textDocument"];
                let text = document["text"].as_str().unwrap().to_owned();
                self.tell(document, text);
            }
            ("textDocument/didChange", _) if self.has("quick") => {
                let document = &params["textDocument"];
                let column = document["version"].as_i64().unwrap() % 30;
                let end = json!({"line": 0, "character": column + 1});
                let range = json!({"start": {"line": 0, "character": 0}, "end": end});
                self.publish(document, &[json!({"range": range, "message": "here"})]);
            }
            ("textDocument/didChange", _) => {
                let document = &params["textDocument"];
                let uri = document["uri"].as_str().unwrap();
                let mut text = self.texts.remove(uri).expect("a text that isn't open");
                for change in params["contentChanges"].as_array().unwrap() {
                    let new = change["text"].as_str().unwrap();
                    if change["range"].is_null() {
                        new.clone_into(&mut text);
                    } else {
                        let start = self.byte(&text, &change["range"]["start"]);
                        let end = self.byte(&text, &change["range"]["end"]);
                        text.replace_range(start..end, new);
                    }
                }
                self.tell(document, text);
            }
            ("textDocument/didClose", _) => {
                let uri = params["textDocument"]["uri"].as_str().unwrap();
                self.texts.remove(uri).expect("a text that isn't open");
            }
            ("" | "$/cancelRequest", _) => {}
            (_, Value::Null) => {}
            (method, _) if self.value("silent") == Some(method) => {}
            (method, id) => {
                if self.has("huge") && method == "textDocument/hover" {
                    let much = "x".repeat(33 << 20);
                    send(&json!({"jsonrpc": "2.0", "id": 4_000_000, "result": much}));
                }
                let answer = self.answer(method, params);
                let is_error = answer["error"].is_object();
                let (name, value) = match is_error {
                    true => ("error", answer["error"].clone()),
                    false => ("result", answer),
                };
                send(&json!({"jsonrpc": "2.0", "id": id, name: value}));
            }
        }
    }

    fn greeted(&self) {
        let ask = |id: Value, method: &str, params: Value| {
            send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        };
        if let Some(watchers) = self.value("watch") {
            let watchers: Value = serde_json::from_str(watchers).unwrap();
            let method = "workspace/didChangeWatchedFiles";
            let options = json!({"watchers": watchers});
            let registration = json!({"id": "files", "method": method, "registerOptions": options});
            let params = json!({"registrations": [registration]});
            ask("watch".into(), "client/registerCapability", params);
        }
        if self.has("asks") {
            let items = json!({"items": [{"section": "a"}, {"section": "b"}]});
            ask(7.into(), "workspace/configuration", items);
            ask("folders".into(), "workspace/workspaceFolders", Value::Null);
            ask("edit".into(), "workspace/applyEdit", json!({"edit": {"changes": {}}}));
            ask("window".into(), "window/showMessageRequest", json!({"message": "Install it?"}));
            ask("odd".into(), "fake/unheardOf", Value::Null);
        }
        while self.has("flood") {
            ask(1.into(), "workspace/configuration", json!({"items": vec![json!({}); 10_000]}));
        }
        if self.has("deaf") {
            sleep(Duration::from_secs(120));
        }
    }

    fn answer(&self, method: &str, params: &Value) -> Value {
        if let Some(answer) = self.answers.get(method) {
            return answer.clone();
        }
        let text = || &self.texts[params["textDocument"]["uri"].as_str().unwrap()];
        match method {
            "initialize" => {
                let mut can = json!({
                    "textDocumentSync": {
                        "openClose": true,
                        "change": if self.has("whole") { 1 } else { 2 },
                        "save": {"includeText": true},
                    },
                    "completionProvider": {"triggerCharacters": ["."]},
                    "signatureHelpProvider": {
                        "triggerCharacters": ["("],
                        "retriggerCharacters": [","],
                    },
                    "hoverProvider": true,
                    "definitionProvider": true,
                    "referencesProvider": true,
                    "documentSymbolProvider": true,
                    "documentFormattingProvider": true,
                    "foldingRangeProvider": true,
                    "renameProvider": true,
                });
                if let Some(said) = self.value("can") {
                    can = serde_json::from_str(said).unwrap();
                }
                if self.has("utf8") {
                    can["positionEncoding"] = "utf-8".into();
                }
                json!({"capabilities": can})
            }
            // What it was asked with, for the test to see.
            "textDocument/completion" => {
                let context = params["context"].to_string();
                json!({"isIncomplete": true, "items": [{"label": context}, {"no": "label"}]})
            }
            "textDocument/signatureHelp" => {
                json!({"signatures": [{"label": params["context"].to_string()}]})
            }
            "textDocument/hover" => json!({"contents": {"kind": "markdown", "value": text()}}),
            "textDocument/rename" => {
                let text = text();
                let at = self.byte(text, &params["position"]);
                let is_word = |letter: char| letter.is_alphanumeric();
                let start = text[..at].rfind(|letter| !is_word(letter)).map_or(0, |at| at + 1);
                let word = text[start..].split(|letter| !is_word(letter)).next().unwrap();
                let edits: Vec<_> = self
                    .places(text, word)
                    .map(|range| json!({"range": range, "newText": params["newName"]}))
                    .collect();
                json!({"changes": {params["textDocument"]["uri"].as_str().unwrap(): edits}})
            }
            _ => Value::Null,
        }
    }

    fn tell(&mut self, document: &Value, text: String) {
        let mut found = Vec::new();
        for (word, severity) in [("bad", 2), ("worst", 1), ("faint", 4)] {
            let message = format!("a {word} word");
            found
                .extend(self.places(&text, word).map(
                    |range| json!({"range": range, "message": message, "severity": severity}),
                ));
        }
        self.texts.insert(document["uri"].as_str().unwrap().to_owned(), text);
        self.publish(document, &found);
    }

    fn publish(&self, document: &Value, found: &[Value]) {
        let (uri, version) = (&document["uri"], &document["version"]);
        send(&json!({
            "jsonrpc": "2.0",
            "method": "textDocument/publishDiagnostics",
            "params": {"uri": uri, "version": version, "diagnostics": found},
        }));
    }

    fn places<'a>(&self, text: &'a str, word: &'a str) -> impl Iterator<Item = Value> + 'a {
        let is_utf8 = self.has("utf8");
        let place = move |at: usize| {
            let line = text[..at].rfind('\n').map_or(0, |end| end + 1);
            let before = &text[line..at];
            let column = if is_utf8 { before.len() } else { before.encode_utf16().count() };
            json!({"line": text[..line].matches('\n').count(), "character": column})
        };
        let range = move |at: usize| json!({"start": place(at), "end": place(at + word.len())});
        text.match_indices(word).map(move |(at, _)| range(at))
    }

    fn byte(&self, text: &str, place: &Value) -> usize {
        let number = |name: &str| usize::try_from(place[name].as_u64().unwrap()).unwrap();
        let mut start = 0;
        for _ in 0..number("line") {
            start += text[start..].find('\n').expect("a line past the last") + 1;
        }
        let mut left = number("character");
        for (at, letter) in text[start..].char_indices() {
            if left == 0 {
                return start + at;
            }
            assert!(!matches!(letter, '\r' | '\n'), "a column past its line");
            let length = if self.has("utf8") { letter.len_utf8() } else { letter.len_utf16() };
            left = left.checked_sub(length).expect("a column inside a letter");
        }
        assert_eq!(left, 0, "a column past the text");
        text.len()
    }
}
