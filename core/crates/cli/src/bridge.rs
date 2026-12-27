//! The pane's own door to Overterm's MCP bridge (Swift's `CLIBridge`,
//! `CLIClient`): its address (`OVERTERM_MCP_URL`) and its token
//! (`OVERTERM_MCP_TOKEN`), from the environment Overterm gave the pane,
//! nothing else read, nothing written. The token goes only into the
//! request's Authorization header, only to this computer's loopback.

use serde_json::{Map, Value, json};

pub const URL_VARIABLE: &str = "OVERTERM_MCP_URL";
pub const TOKEN_VARIABLE: &str = "OVERTERM_MCP_TOKEN";
/// What a call says of itself in `params._meta`: the bridge names the caller
/// "the overterm command" in its asks and its log.
pub const CALLER_KEY: &str = "overterm/caller";
pub const CALLER_VALUE: &str = "cli";

/// What ends a run early: its sentence and exit code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub message: String,
    pub code: i32,
}

impl Failure {
    pub fn new(message: impl Into<String>, code: i32) -> Failure {
        Failure { message: message.into(), code }
    }
}

/// An `http://` address, as much of it as the command needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Address {
    pub scheme: String,
    pub host: String,
    pub port: Option<u16>,
    pub path: String,
}

impl Address {
    /// `None` for what isn't an address.
    pub fn parse(text: &str) -> Option<Address> {
        if text.is_empty() || text.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return None;
        }
        let (scheme, rest) = text.split_once("://")?;
        if scheme.is_empty()
            || !scheme.chars().next()?.is_ascii_alphabetic()
            || !scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
        {
            return None;
        }
        let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let authority = &rest[..end];
        let after = &rest[end..];
        let path = &after[..after.find(['?', '#']).unwrap_or(after.len())];
        let host_port = authority.rsplit_once('@').map_or(authority, |(_, it)| it);
        let (host, port) = match host_port.strip_prefix('[') {
            Some(inner) => {
                let (host, after) = inner.split_once(']')?;
                (host, after.strip_prefix(':'))
            }
            None => match host_port.rsplit_once(':') {
                Some((host, port)) => (host, Some(port)),
                None => (host_port, None),
            },
        };
        let port = match port {
            None | Some("") => None,
            Some(port) => Some(port.parse::<u16>().ok()?),
        };
        Some(Address {
            scheme: scheme.to_owned(),
            host: host.to_owned(),
            port,
            path: path.to_owned(),
        })
    }

    /// Said without its path's pane tag: where, not whose.
    pub fn shown(&self) -> String {
        let host = if self.host.is_empty() { "?".to_owned() } else { self.host.clone() };
        let port = self.port.map_or_else(|| "?".to_owned(), |port| port.to_string());
        format!("{host}:{port}")
    }
}

/// The pane's bridge.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bridge {
    pub address: Address,
    /// As given, for the request; the path it names is the pane's.
    pub url: String,
    pub token: String,
}

impl Bridge {
    /// The pane's bridge, or why there is none (exit 2).
    pub fn from_environment(
        environment: &dyn Fn(&str) -> Option<String>,
    ) -> Result<Bridge, Failure> {
        let token = environment(TOKEN_VARIABLE).unwrap_or_default();
        let url = environment(URL_VARIABLE).unwrap_or_default();
        if token.is_empty() && url.is_empty() {
            return Err(Failure::new(
                "overterm: run this inside an Overterm pane — it reaches that pane's tools through OVERTERM_MCP_URL and OVERTERM_MCP_TOKEN, which only Overterm's panes have.",
                2,
            ));
        }
        if url.is_empty() || token.is_empty() {
            return Err(Failure::new(
                "overterm: this pane has no Overterm tools now. Agents get them while one of Settings' agent tools is on (Browser, Notes, Docker…); open a new tab after turning one on.",
                2,
            ));
        }
        match Address::parse(&url).filter(is_loopback) {
            Some(address) => Ok(Bridge { address, url, token }),
            None => Err(Failure::new(
                format!(
                    "overterm: {URL_VARIABLE} is not this Mac's Overterm; the pane's token is sent only to 127.0.0.1."
                ),
                2,
            )),
        }
    }
}

/// http to this computer alone, at a pane's path (`/mcp/<tag>`).
pub fn is_loopback(address: &Address) -> bool {
    address.scheme == "http"
        && ["127.0.0.1", "localhost", "::1"].contains(&address.host.as_str())
        && address.path.starts_with("/mcp/")
}

/// Nobody answered at the bridge's address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unanswered;

/// One POST to the bridge: its status and its answer's bytes.
pub trait Transport {
    fn post(&self, body: &[u8], bridge: &Bridge) -> Result<(u16, Vec<u8>), Unanswered>;
}

/// JSON-RPC to the bridge, a message at a time, no session.
pub struct Client<'a> {
    pub bridge: &'a Bridge,
    pub transport: &'a dyn Transport,
}

impl Client<'_> {
    /// `method`'s result, the call tagged as the command's.
    pub fn send(
        &self,
        method: &str,
        mut params: Map<String, Value>,
    ) -> Result<Map<String, Value>, Failure> {
        params.insert("_meta".into(), json!({ CALLER_KEY: CALLER_VALUE }));
        let message = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
        let body = serde_json::to_vec(&message)
            .map_err(|_| Failure::new("overterm: the arguments aren't JSON.", 2))?;
        let Ok((status, data)) = self.transport.post(&body, self.bridge) else {
            return Err(Failure::new(
                format!(
                    "overterm: Overterm isn't answering at {} — it quit, or Settings turned the agents' tools off since this pane opened.",
                    self.bridge.address.shown()
                ),
                3,
            ));
        };
        match status {
            200 => {}
            401 | 404 => {
                return Err(Failure::new(
                    "overterm: Overterm refused this pane's token — the pane outlived the Overterm that opened it. Run it in a new tab.",
                    3,
                ));
            }
            other => {
                return Err(Failure::new(
                    format!("overterm: the bridge answered HTTP {other}."),
                    3,
                ));
            }
        }
        let Ok(Value::Object(answer)) = serde_json::from_slice::<Value>(&data) else {
            return Err(Failure::new("overterm: the bridge's answer isn't JSON-RPC.", 3));
        };
        if let Some(Value::Object(error)) = answer.get("error") {
            let text = error.get("message").and_then(Value::as_str).unwrap_or("The call failed.");
            // -32602: the call was wrong (an argument, the tool's name).
            let code =
                if error.get("code").and_then(Value::as_i64) == Some(-32602) { 2 } else { 3 };
            return Err(Failure::new(text, code));
        }
        Ok(answer.get("result").and_then(Value::as_object).cloned().unwrap_or_default())
    }
}
