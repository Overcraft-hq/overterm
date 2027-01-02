//! Where an agent's browser may go without asking (Swift's `AgentHosts` and
//! `AgentHostGate`). The browser column shares one store of cookies with
//! the person using it, so an agent that could open anything could act
//! wherever they are signed in — an admin panel, told to by a line it read
//! on a page. Agents keep to `browser.agentHosts` (the machine's own, by
//! default: what is being built); any other host is asked once a run,
//! naming the tab and agent. Pages on no host — a file, about:, data: —
//! are never asked. The person's own use of the column is never checked.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use crate::url::Url;

/// `browser.agentHosts`' default: this machine's own addresses.
pub const DEFAULTS: [&str; 5] = ["localhost", "127.0.0.1", "[::1]", "0.0.0.0", "*.localhost"];

/// How long the guard stays on the page after an agent's call (a handler
/// that awaits before it navigates). Past that, a page sending itself
/// elsewhere isn't stopped — the next read asks.
pub const GUARD_TAIL: Duration = Duration::from_secs(2);

/// The host a page at `url` is on, lowercased, as patterns match it; none
/// for a page on no host (file:, about:, data:, blob:, javascript:) —
/// never asked.
pub fn host_of(url: &Url) -> Option<String> {
    match url.scheme_lowercased().as_deref() {
        Some("http" | "https") => Some(normalized(&url.host().unwrap_or_default())),
        _ => None,
    }
}

/// Whether `host` is on `list`: a name or address as written, `*.name` any
/// name under it (not the name itself), `*` every host. A pattern pasted as
/// a URL or with a port is read for its host alone.
pub fn allows(host: &str, list: &[impl AsRef<str>]) -> bool {
    list.iter().any(|it| matches(host, it.as_ref()))
}

pub fn matches(host: &str, pattern: &str) -> bool {
    let pattern = normalized(pattern);
    if pattern.is_empty() || host.is_empty() {
        return false;
    }
    if pattern == "*" {
        return true;
    }
    if let Some(suffix) = pattern.strip_prefix('*')
        && suffix.starts_with('.')
    {
        return host.ends_with(suffix) && host.chars().count() > suffix.chars().count();
    }
    host == pattern
}

/// A host or a pattern as compared: lowercased, its scheme, path, port,
/// IPv6 brackets and trailing dot left out.
pub fn normalized(text: &str) -> String {
    let mut text = text.trim_matches(char::is_whitespace).to_lowercase();
    if let Some(at) = text.find("://") {
        text = text[at + 3..].to_owned();
    }
    if let Some(at) = text.find(['/', '?', '#']) {
        text.truncate(at);
    }
    if let Some(at) = text.rfind('@') {
        text = text[at + 1..].to_owned();
    }
    if text.starts_with('[') {
        // [::1]:3000 — the address inside the brackets.
        if let Some(close) = text.find(']') {
            text = text[1..close].to_owned();
        }
    } else if text.matches(':').count() == 1
        && let Some(colon) = text.find(':')
    {
        // A name or an IPv4 address with a port; a bare IPv6 address keeps its colons.
        text.truncate(colon);
    }
    while text.ends_with('.') {
        text.pop();
    }
    text
}

/// What the question shows of a URL: scheme, host, port and path — never
/// its query, fragment or credentials, where tokens travel.
pub fn shown(url: &Url) -> String {
    url.without_credentials_query_fragment()
}

/// A question for the person, as a confirmation sheet asks it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub title: String,
    pub detail: String,
    pub button: String,
    pub cancel: String,
}

/// The question for `host`: what the agent wants there, the page, and what
/// allowing means — the person's cookies go with it.
pub fn question(host: &str, url: &Url, doing: &str) -> Question {
    Question {
        title: format!("Let the agent's browser use {host}?"),
        detail: format!(
            "It wants to {doing}: {}\n\n{host} isn't one of the hosts agents' browsers use without asking (Settings ▸ Browser ▸ Agents). The browser shares your cookies: where you are signed in on {host}, the agent is too. Allowed, no agent's browser is asked about it again until Overterm quits.",
            shown(url)
        ),
        button: format!("Allow {host}"),
        cancel: "Don't Allow".to_owned(),
    }
}

/// What the agent reads when the person said no.
pub fn declined(host: &str) -> String {
    format!(
        "The person didn't allow {host} for the agent's browser this session: it isn't one of the hosts in Settings ▸ Browser ▸ Agents (browser.agentHosts). Nothing was opened, read or done there."
    )
}

/// What the agent reads when a page it acted on tried to send something to
/// a host that was then allowed: nothing was sent, so it does it again.
pub fn repeat_after_allowing(host: &str, method: &str) -> String {
    format!(
        "The page tried to {method} to {host}, which wasn't allowed yet: it was stopped before anything was sent. The person has allowed {host} now — do the same again."
    )
}

/// What the gate makes of an agent's call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// It goes: on the list, on no host, or allowed this run.
    Go,
    /// Refused: the person said no this run. The agent reads the message.
    Refused(String),
    /// Ask the person this; then tell the gate with [`Gate::answered`].
    Ask { host: String, question: Question },
    /// A question for this host is open already: wait for its answer, the
    /// one [`Gate::answered`] gives the asker.
    Wait { host: String },
}

/// This run's answers about hosts off `browser.agentHosts`. An answer holds
/// until Overterm quits — allowed, not asked again; declined, refused
/// without asking (the agent would otherwise ask at every step). One
/// question a host: the calls that come while it is open wait for it.
#[derive(Clone, Debug, Default)]
pub struct Gate {
    answers: HashMap<String, bool>,
    asking: HashSet<String>,
}

impl Gate {
    pub fn new() -> Gate {
        Gate::default()
    }

    /// Each host's answer this run, for every agent.
    pub fn answers(&self) -> &HashMap<String, bool> {
        &self.answers
    }

    /// Forgets this run's answers (a scenario's start).
    pub fn reset(&mut self) {
        self.answers.clear();
    }

    /// Whether a host may be used now without asking: on `list`, or allowed this run.
    pub fn allows(&self, url: &Url, list: &[impl AsRef<str>]) -> bool {
        match host_of(url) {
            None => true,
            Some(host) => allows(&host, list) || self.answers.get(&host) == Some(&true),
        }
    }

    /// What a call to `url` comes to now; an `Ask` holds the host's question
    /// open until [`Gate::answered`].
    pub fn check(&mut self, url: &Url, list: &[impl AsRef<str>], doing: &str) -> Verdict {
        let Some(host) = host_of(url) else { return Verdict::Go };
        if allows(&host, list) {
            return Verdict::Go;
        }
        if let Some(answer) = self.answers.get(&host) {
            return if *answer { Verdict::Go } else { Verdict::Refused(declined(&host)) };
        }
        if self.asking.contains(&host) {
            return Verdict::Wait { host };
        }
        self.asking.insert(host.clone());
        let question = question(&host, url, doing);
        Verdict::Ask { host, question }
    }

    /// The person's answer to the question about `host`: `None` when nobody
    /// answered (the question is closed, nothing kept, and the calls that
    /// waited end as the asker's did). The verdict is the asker's and every
    /// waiting call's.
    pub fn answered(&mut self, host: &str, allowed: Option<bool>) -> Option<Verdict> {
        self.asking.remove(host);
        let allowed = allowed?;
        self.answers.insert(host.to_owned(), allowed);
        Some(if allowed { Verdict::Go } else { Verdict::Refused(declined(host)) })
    }
}

/// A main-frame navigation an agent's call set off that its hosts didn't
/// allow, stopped before it was sent (Swift's `BlockedNavigation`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stopped {
    pub address: String,
    /// GET is loaded again once allowed; anything else (a form's POST)
    /// only the agent can send again.
    pub method: String,
    /// The page it was stopped in, where it is followed.
    pub page: u64,
}

/// One tab's guard while agents' calls run (Swift's `BrowserWorkspace`
/// `holdAgentGuard` and its fields): how many calls hold it, the pages it
/// holds — the one a call acts on and those opened while it runs — and what
/// it stopped, by page. A load the person asked for is never held; that is
/// the page's to tell ([`is_personal`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NavigationGuard {
    holds: usize,
    pages: HashSet<u64>,
    stopped: HashMap<u64, Stopped>,
}

impl NavigationGuard {
    /// A call begins, acting on `active`. A hold over none forgets what an
    /// earlier one stopped after its call: stale.
    pub fn hold(&mut self, active: Option<u64>) {
        if self.holds == 0 {
            self.stopped.clear();
            self.pages.clear();
        }
        self.holds += 1;
        self.pages.extend(active);
    }

    /// One hold ends (its tail over); the last lets go of every page.
    pub fn release(&mut self) {
        self.holds = self.holds.saturating_sub(1);
        if self.holds == 0 {
            self.pages.clear();
        }
    }

    pub fn is_holding(&self) -> bool {
        self.holds > 0
    }

    /// A page made while a call runs — one it opened, a popup of a page — is
    /// held as the page the call acts on.
    pub fn opened(&mut self, page: u64) {
        if self.holds > 0 {
            self.pages.insert(page);
        }
    }

    /// Whether `page`'s own navigations are held now.
    pub fn holds(&self, page: u64) -> bool {
        self.holds > 0 && self.pages.contains(&page)
    }

    /// The page told of a navigation it stopped.
    pub fn stopped(&mut self, stopped: Stopped) {
        self.stopped.insert(stopped.page, stopped);
    }

    /// What it stopped last in `page`, once.
    pub fn take(&mut self, page: Option<u64>) -> Option<Stopped> {
        self.stopped.remove(&page?)
    }

    /// The page is gone: nothing of it is held.
    pub fn forget(&mut self, page: u64) {
        self.pages.remove(&page);
        self.stopped.remove(&page);
    }
}

/// Whether a main-frame navigation to `address` is the load the person (or
/// an agent's checked navigate) asked for: the first one after it, to the
/// same host and port — never held.
pub fn is_personal(asked: Option<&str>, address: &str) -> bool {
    let place = |it: &str| Url::parse(it).map(|it| (it.host(), it.port()));
    asked.is_some_and(|asked| place(asked).is_some() && place(asked) == place(address))
}

/// Whether the page's policy stops a navigation: a guard is on, it is the
/// main frame's (a frame's, a fetch's or an image's request isn't a
/// navigation of the page), not the person's own load, and the guard says
/// no to it.
pub fn stops(
    guarded: bool,
    main_frame: bool,
    personal: bool,
    allowed: impl FnOnce() -> bool,
) -> bool {
    guarded && main_frame && !personal && !allowed()
}

#[cfg(test)]
mod guard_tests {
    use super::*;

    #[test]
    fn a_guard_holds_its_pages_while_calls_run() {
        let mut guard = NavigationGuard::default();
        assert!(!guard.holds(1));
        guard.hold(Some(1));
        guard.hold(None);
        guard.opened(2);
        assert!(guard.holds(1) && guard.holds(2) && !guard.holds(3));
        guard.stopped(Stopped { address: "https://a.test/".into(), method: "GET".into(), page: 2 });
        assert_eq!(guard.take(Some(1)), None);
        assert_eq!(guard.take(Some(2)).map(|it| it.page), Some(2));
        assert_eq!(guard.take(Some(2)), None, "once");
        // Nested: the first release keeps it.
        guard.release();
        assert!(guard.holds(1));
        guard.stopped(Stopped {
            address: "https://b.test/".into(),
            method: "POST".into(),
            page: 1,
        });
        guard.release();
        assert!(!guard.holds(1) && !guard.is_holding());
        guard.opened(4);
        assert!(!guard.holds(4), "nothing is held between calls");
        // A new hold over none: what the last stopped is stale.
        guard.hold(Some(1));
        assert_eq!(guard.take(Some(1)), None);
        guard.forget(1);
        assert!(!guard.holds(1));
        guard.release();
        guard.release();
        assert!(!guard.is_holding());
    }

    #[test]
    fn the_persons_load_and_frames_are_never_stopped() {
        assert!(is_personal(Some("http://localhost:3000/a"), "http://localhost:3000/b"));
        assert!(!is_personal(Some("http://localhost:3000/a"), "http://localhost:3001/a"));
        assert!(!is_personal(Some("http://localhost:3000/a"), "https://example.test/"));
        assert!(!is_personal(None, "http://localhost:3000/"));
        assert!(stops(true, true, false, || false));
        assert!(!stops(true, true, false, || true));
        assert!(!stops(true, false, false, || false), "a frame");
        assert!(!stops(true, true, true, || false), "the person's");
        assert!(!stops(false, true, false, || false), "no call runs");
    }
}
