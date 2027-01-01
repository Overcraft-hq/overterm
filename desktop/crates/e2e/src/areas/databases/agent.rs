//! An agent as the bridge knows it, for the database scenarios that call its
//! tools: its pane's address and key, read from what the pane's shell was
//! given (`env`), and its calls made on threads of their own.

use std::io::{Read as _, Write as _};
use std::net::TcpStream;
use std::thread::JoinHandle;
use std::time::Duration;

use overterm_platform::Folder;
use serde_json::{Value, json};

use crate::Run;

const LONG: Duration = Duration::from_secs(20);

#[derive(Clone)]
pub struct Agent {
    address: String,
    key: String,
}

impl Agent {
    /// The first tab's shell asked what it was given; the agent it makes.
    pub fn of_first_tab(run: &mut Run<'_>) -> Option<Agent> {
        let home = run.drive().platform().folders().path(Folder::Home).to_owned();
        run.drive().type_text("env >making; mv making made\r");
        let made = home.join("made");
        run.eventually(LONG, |_| made.exists());
        let environment = std::fs::read_to_string(&made).unwrap_or_default();
        let named = |name: &str| {
            let mut lines = environment.lines();
            lines.find_map(|it| it.strip_prefix(name)?.strip_prefix('=')).map(str::to_owned)
        };
        Some(Agent { address: named("OVERTERM_MCP_URL")?, key: named("OVERTERM_MCP_TOKEN")? })
    }

    fn asks(&self, method: &str, params: &Value) -> Option<Value> {
        let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
        let body = body.to_string();
        let (host, path) = self.address.strip_prefix("http://")?.split_once('/')?;
        let mut stream = TcpStream::connect(host).ok()?;
        stream.set_read_timeout(Some(Duration::from_secs(60))).ok()?;
        let (key, length) = (&self.key, body.len());
        write!(
            stream,
            "POST /{path} HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {key}\r\nContent-Length: {length}\r\n\r\n{body}"
        )
        .ok()?;
        let mut back = String::new();
        let _ = stream.read_to_string(&mut back);
        serde_json::from_str(back.split_once("\r\n\r\n")?.1).ok()
    }

    pub fn tools(&self) -> Vec<String> {
        let said = self.asks("tools/list", &json!({})).unwrap_or_default();
        let tools = said["result"]["tools"].as_array().cloned().unwrap_or_default();
        tools.iter().filter_map(|it| it["name"].as_str().map(str::to_owned)).collect()
    }

    /// Its text — or the error it said —, on a thread of its own.
    pub fn calls(&self, tool: &'static str, arguments: Value) -> JoinHandle<String> {
        let agent = self.clone();
        std::thread::spawn(move || {
            let params = json!({"name": tool, "arguments": arguments});
            let said = agent.asks("tools/call", &params).unwrap_or_default();
            if let Some(error) = said["error"]["message"].as_str() {
                return error.to_owned();
            }
            let parts = said["result"]["content"].as_array().cloned().unwrap_or_default();
            parts.iter().filter_map(|it| it["text"].as_str()).collect()
        })
    }
}

/// What a tool said, the app let run meanwhile.
pub fn answer(run: &mut Run<'_>, call: JoinHandle<String>) -> String {
    if run.eventually(LONG, |_| call.is_finished()) {
        call.join().unwrap_or_default()
    } else {
        "no answer".into()
    }
}
