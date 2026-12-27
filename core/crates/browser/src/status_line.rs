//! The line under a page (Swift's `BrowserStatusLine`): what its console,
//! network log and agents have to say, in words — "127 requests, 3
//! failed", never a bare number — and whether there is anything to say.

/// `browser.statusLine`: when the line shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mode {
    /// Only while it has something to say, or the drawer is open.
    Auto,
    Always,
    /// Never while the drawer is shut: it opens from ⋯.
    Never,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Auto, Mode::Always, Mode::Never];

    pub fn name(self) -> &'static str {
        match self {
            Mode::Auto => "auto",
            Mode::Always => "always",
            Mode::Never => "never",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Mode::Auto => "When the page has something to say",
            Mode::Always => "Always",
            Mode::Never => "Never",
        }
    }
}

/// What the page has to say.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Facts {
    pub errors: usize,
    pub warnings: usize,
    pub logged: usize,
    pub requests: usize,
    pub failed: usize,
    /// Whether the network log is kept for the page at all.
    pub network_available: bool,
    pub actions: usize,
    pub refused: usize,
    pub actions_failed: usize,
    /// Whether an agent can reach the page (its access chip is ✦).
    pub agents_reach: bool,
}

impl Default for Facts {
    fn default() -> Facts {
        Facts {
            errors: 0,
            warnings: 0,
            logged: 0,
            requests: 0,
            failed: 0,
            network_available: true,
            actions: 0,
            refused: 0,
            actions_failed: 0,
            agents_reach: true,
        }
    }
}

/// The drawer's tabs, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tab {
    Console,
    Network,
    Storage,
    Agent,
}

impl Tab {
    pub const ALL: [Tab; 4] = [Tab::Console, Tab::Network, Tab::Storage, Tab::Agent];

    pub fn name(self) -> &'static str {
        match self {
            Tab::Console => "console",
            Tab::Network => "network",
            Tab::Storage => "storage",
            Tab::Agent => "agent",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Tab::Console => "Console",
            Tab::Network => "Network",
            Tab::Storage => "Storage",
            Tab::Agent => "Agent",
        }
    }
}

/// One part of the line: which drawer tab it opens, and its words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub tab: Tab,
    pub text: String,
    /// Drawn in the error's colour.
    pub alarming: bool,
}

/// The console's part: errors and warnings, else how much was logged.
pub fn console(errors: usize, warnings: usize, logged: usize) -> String {
    let mut parts = Vec::new();
    if errors > 0 {
        parts.push(format!("✕ {errors}"));
    }
    if warnings > 0 {
        parts.push(format!("⚠ {warnings}"));
    }
    if parts.is_empty() {
        return if logged == 1 { "1 logged".to_owned() } else { format!("{logged} logged") };
    }
    parts.join("  ")
}

/// The network log's part, in words.
pub fn requests(total: usize, failed: usize, available: bool) -> String {
    if !available {
        return "requests unavailable".to_owned();
    }
    let count = if total == 1 { "1 request".to_owned() } else { format!("{total} requests") };
    if failed > 0 { format!("{count}, {failed} failed") } else { count }
}

/// The agents' part: "✦ 6 actions · 1 refused · 1 failed".
pub fn actions(count: usize, refused: usize, failed: usize) -> String {
    let mut text = "✦ ".to_owned()
        + &if count == 1 { "1 action".to_owned() } else { format!("{count} actions") };
    if refused > 0 {
        text += &format!(" · {refused} refused");
    }
    if failed > 0 {
        text += &format!(" · {failed} failed");
    }
    text
}

/// The parts the line shows: only those with news — problems logged,
/// requests made, an agent's actions on a page agents reach.
pub fn parts(facts: &Facts) -> Vec<Part> {
    let mut parts = Vec::new();
    if facts.errors > 0 || facts.warnings > 0 {
        parts.push(Part {
            tab: Tab::Console,
            text: console(facts.errors, facts.warnings, facts.logged),
            alarming: facts.errors > 0,
        });
    }
    if !facts.network_available || facts.requests > 0 {
        parts.push(Part {
            tab: Tab::Network,
            text: requests(facts.requests, facts.failed, facts.network_available),
            alarming: facts.failed > 0,
        });
    }
    if facts.agents_reach && facts.actions > 0 {
        parts.push(Part {
            tab: Tab::Agent,
            text: actions(facts.actions, facts.refused, facts.actions_failed),
            alarming: facts.actions_failed > 0,
        });
    }
    parts
}

/// The whole line as words, the parts joined.
pub fn text(facts: &Facts) -> String {
    parts(facts).into_iter().map(|it| it.text).collect::<Vec<_>>().join("  ·  ")
}

/// Whether the line shows: as `mode` says, `auto` only with news or with
/// the drawer open.
pub fn shows(mode: Mode, facts: &Facts, drawer_open: bool) -> bool {
    match mode {
        Mode::Always => true,
        Mode::Never => drawer_open,
        Mode::Auto => drawer_open || !parts(facts).is_empty(),
    }
}

/// The drawer's tabs a page offers: Agent only where agents reach it.
pub fn tabs(agents_reach: bool) -> Vec<Tab> {
    Tab::ALL.into_iter().filter(|it| *it != Tab::Agent || agents_reach).collect()
}
