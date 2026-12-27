//! What the Browser panel's Servers and the new-page view list (Swift's
//! `BrowserServers`): a tab's listeners as servers a person opens, named by
//! what runs them — `vite :5173`, not `127.0.0.1:50060 · 2.1.358` — and the
//! agents' own listeners left out.

use crate::start::trimmed;

/// The agents' process names (Swift's `Agent.of(processName:)`): a
/// listener of one is the agent's, never a server of the person's.
const AGENT_PROCESSES: &[&str] = &["claude", "codex", "opencode", "pi"];

/// Whether a listener is an agent's own rather than a server of the
/// person's: an agent's process by name, Claude Code's title — its version
/// number, `2.1.358` —, or an MCP server's (a name holding `mcp`).
/// Overterm's own bridge is the app's listener, never a tab's.
pub fn is_agent_listener(process: &str) -> bool {
    let name = trimmed(process);
    AGENT_PROCESSES.contains(&name)
        || looks_like_version(name)
        || name.to_lowercase().contains("mcp")
}

/// `2.1.358`, `1.0`: digits and dots only, a dot between digits.
pub fn looks_like_version(name: &str) -> bool {
    let parts: Vec<&str> = name.split('.').collect();
    parts.len() >= 2 && parts.iter().all(|it| !it.is_empty() && it.chars().all(char::is_numeric))
}

/// One listener as the panel and the new-page view name it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    /// What runs it: the command (`vite`, `node`), a container's service, a
    /// forward's target.
    pub name: String,
    /// `:5173` on localhost, else the endpoint (`127.0.0.1:8080`).
    pub place: String,
    /// What kind of thing serves it, said after the place: `docker`,
    /// `port-forward`; empty for a process of the tab's.
    pub via: String,
}

/// A tab's listener, as the census says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Listener<'a> {
    pub process: &'a str,
    pub endpoint: &'a str,
    pub port: u16,
    /// The container it is published from.
    pub container: Option<&'a str>,
    /// A port-forward's.
    pub is_forward: bool,
}

/// A listener named: the command, its port — `:5173` when it is on this
/// machine — and what it comes through.
pub fn name(listener: Listener<'_>) -> Named {
    let endpoint = listener.endpoint;
    let local = ["localhost:", "127.0.0.1:", "[::1]:"].iter().any(|it| endpoint.starts_with(it));
    let place = if local { format!(":{}", listener.port) } else { endpoint.to_owned() };
    let name = trimmed(listener.process);
    let or = |fallback: &str| if name.is_empty() { fallback.to_owned() } else { name.to_owned() };
    if listener.is_forward {
        return Named { name: or("forward"), place, via: "port-forward".to_owned() };
    }
    if let Some(container) = listener.container {
        return Named { name: or(container), place, via: "docker".to_owned() };
    }
    Named { name: or("server"), place, via: String::new() }
}
