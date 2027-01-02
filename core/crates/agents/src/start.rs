//! How an agent is started and its conversation picked up again: a program and its
//! words, each a word of its own. No shell splits them; who types them into one
//! that is open quotes each.
//!
//! What Overterm adds holds for that one start, and is written into no agent's own
//! settings: how it reaches Overterm's tools, how it says that it waits, and which
//! commands are refused it ([`Denials`]). The key of a pane's tools is in the pane's
//! environment and nowhere else: what is here says its name.

use std::collections::HashSet;
use std::fmt;
use std::path::{Path, PathBuf};

use overterm_activity::agent::Agent;
use serde::de::{Deserializer as _, MapAccess, Visitor};
use serde_json::json;
use serde_json::value::RawValue;

use crate::denials::Denials;
use crate::isolation::{self, Asked, Isolation, NotIsolated};

/// The tools' name in every agent's settings. Their prompts know them by it.
const TOOLS: &str = "overterm-browser";
/// Of the pane's environment, for the agents that fill it in themselves.
const ADDRESS: &str = "OVERTERM_MCP_URL";
const KEY: &str = "OVERTERM_MCP_TOKEN";

/// Which conversation an agent begins with.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Conversation {
    #[default]
    New,
    /// The folder's last one.
    Last,
    /// The person picks it from the agent's own list, where it has one ([`has_list`]).
    /// Else a new one.
    Choose,
    /// This one, by the agent's own name for it.
    Named(String),
}

/// How it asks before it does something, as its program takes that for one start.
/// None of them does away with asking.
#[derive(Debug, PartialEq, Eq)]
pub struct Mode {
    /// As settings.json has it.
    pub name: &'static str,
    pub label: &'static str,
    pub words: &'static [&'static str],
}

/// The modes there are for `agent`, its own default first. None where its program
/// takes none.
pub fn modes(agent: Agent) -> &'static [Mode] {
    const fn mode(name: &'static str, label: &'static str, words: &'static [&'static str]) -> Mode {
        Mode { name, label, words }
    }
    const CLAUDE: &[Mode] = &[
        mode("default", "Claude Code's default — asks before edits and commands", &[]),
        mode(
            "acceptEdits",
            "Accept edits — asks before commands",
            &["--permission-mode", "acceptEdits"],
        ),
        mode("plan", "Plan — reads and proposes, changes nothing", &["--permission-mode", "plan"]),
    ];
    // In words that every version takes, 0.60.1 to 0.180.0 read. `--full-auto`, which
    // stood for the last one's, is gone since 0.126 and the policy `untrusted` since
    // 0.149, as a flag and as a setting: Codex doesn't start when it is given either.
    const CODEX: &[Mode] = &[
        mode("default", "Codex's default", &[]),
        mode("read-only", "Read only — a read-only sandbox", &["--sandbox", "read-only"]),
        mode(
            "untrusted",
            "Reads by itself, asks before it writes or goes online",
            &["--sandbox", "read-only", "--ask-for-approval", "on-request"],
        ),
        mode(
            "auto",
            "Auto in the workspace — writes there, asks to go further",
            &["--sandbox", "workspace-write", "--ask-for-approval", "on-request"],
        ),
    ];
    const GEMINI: &[Mode] = &[
        mode("default", "Gemini CLI's default — asks before edits and commands", &[]),
        mode("auto_edit", "Auto edit — asks before commands", &["--approval-mode", "auto_edit"]),
    ];
    match agent {
        Agent::Claude => CLAUDE,
        Agent::Codex => CODEX,
        Agent::Gemini => GEMINI,
        Agent::Opencode | Agent::Pi => &[],
    }
}

/// Where a pane's tools are.
#[derive(Debug, Clone, Copy)]
pub struct Tools<'a> {
    pub address: &'a str,
    /// The file that says so to Claude Code.
    pub config: &'a str,
}

/// What a start is made of.
#[derive(Debug, Clone, Default)]
pub struct Start<'a> {
    pub conversation: Conversation,
    /// One of the agent's [`modes`]. Another name is its default.
    pub mode: Option<&'a str>,
    /// The person's own words for it, from Settings and from the task: [`words`].
    pub words: Vec<String>,
    pub tools: Option<Tools<'a>>,
    /// Claude Code's settings for this start, as JSON: its hooks.
    pub settings: Option<String>,
    pub denials: Denials,
    /// That it is to run behind its program's own sandbox.
    pub isolated: Option<Asked<'a>>,
    /// Where the files are written that a start names. They are the same for every
    /// pane, and hold no key.
    pub folder: &'a str,
    /// What the pane has in its environment under the names that a start would set.
    pub config_content: Option<&'a str>,
    pub permission: Option<&'a str>,
    /// An administrator's own files for Gemini CLI: it has one place for each, and
    /// they come first.
    pub has_system_defaults: bool,
    pub has_system_policies: bool,
}

/// What is run in a pane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Started {
    pub program: &'static str,
    pub words: Vec<String>,
    /// To be set in its environment.
    pub variables: Vec<(&'static str, String)>,
    /// To be there before it runs, for the person alone to read. Without one of them
    /// it isn't started as it is here: what is refused it would be allowed.
    pub files: Vec<File>,
    /// What isn't refused it, though it should be, for its program knows no way: the
    /// pane says so.
    pub unguarded: Option<String>,
    /// How far it is held, which the pane says for as long as it lives.
    pub isolation: Isolation,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    pub path: String,
    pub text: String,
}

/// Why a conversation can't be picked up again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoConversation {
    /// What should name it is no name of the agent's. It could be a flag.
    NoName,
    /// The agent picks none up by its name.
    NotByName,
}

impl fmt::Display for NoConversation {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Self::NoName => "that isn't the name of a conversation",
            Self::NotByName => "it picks no conversation up by its name",
        })
    }
}

impl std::error::Error for NoConversation {}

/// Why an agent isn't started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotStarted {
    Conversation(NoConversation),
    /// It was to be isolated and can't be. The person is asked ([`Asked::anyway`]), also
    /// where it is one of a session that comes back.
    NotIsolated(NotIsolated),
}

impl From<NoConversation> for NotStarted {
    fn from(why: NoConversation) -> Self {
        Self::Conversation(why)
    }
}

impl fmt::Display for NotStarted {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Conversation(why) => why.fmt(f),
            Self::NotIsolated(why) => why.fmt(f),
        }
    }
}

impl std::error::Error for NotStarted {}

impl Start<'_> {
    pub fn of(self, agent: Agent) -> Result<Started, NotStarted> {
        let mode = modes(agent).iter().find(|it| Some(it.name) == self.mode);
        let mode = mode.map_or(&[][..], |it| it.words);
        let isolation = match &self.isolated {
            None => Isolation::NotAsked,
            Some(asked) => match isolation::of(asked, agent, mode, &self.words) {
                Ok(held) => Isolation::Held(held),
                Err(why) if asked.anyway => Isolation::Not(why),
                Err(why) => return Err(NotStarted::NotIsolated(why)),
            },
        };
        let mut started = Started {
            program: agent.command(),
            words: conversation(agent, &self.conversation)?,
            variables: Vec::new(),
            files: Vec::new(),
            unguarded: self.denials.unguarded(agent, self.has_system_policies),
            isolation,
        };
        let walls = self.isolated.map(|asked| (asked.walls, asked.system));
        let walls = walls.filter(|_| matches!(started.isolation, Isolation::Held(_)));
        match (agent, walls) {
            (Agent::Codex, Some((walls, system))) => {
                let (mode, takes_profile) = isolation::codex_mode(mode);
                started.words.extend(mode.iter().map(|it| it.to_string()));
                let profile =
                    if takes_profile { isolation::codex(&walls, system) } else { Vec::new() };
                // Its tools' key is none of its commands' business.
                let key = format!("shell_environment_policy.filters.{KEY}=\"exclude\"");
                for setting in profile.iter().chain([&key]) {
                    started.add(["-c", setting]);
                }
            }
            _ => started.words.extend(mode.iter().map(|it| it.to_string())),
        }
        // His come before Overterm's: a flag that takes all that follows it is theirs.
        started.words.extend(self.words.iter().cloned());
        match agent {
            Agent::Claude => self.claude(&mut started),
            Agent::Codex => self.codex(&mut started),
            Agent::Opencode => self.opencode(&mut started),
            Agent::Gemini => self.gemini(&mut started),
            Agent::Pi => {
                let file = started.file(self.folder, "pi-notify.ts", PI_SAYS_WHEN_IT_WAITS.into());
                started.add(["-e", &file]);
            }
        }
        Ok(started)
    }

    fn claude(&self, started: &mut Started) {
        if let Some(tools) = self.tools {
            started.add(["--mcp-config", tools.config]);
        }
        // Of two the last counts, and his own are not taken from him.
        let has_own = |flag: &str| {
            self.words.iter().any(|it| it.split('=').next().is_some_and(|name| name == flag))
        };
        if let (Isolation::Held(_), Some(asked)) = (&started.isolation, self.isolated) {
            let hooks = self.settings.as_deref();
            let (name, text) = isolation::claude(&asked.walls, hooks, KEY);
            let file = started.file(self.folder, &name, text);
            started.add(["--settings", &file]);
        } else if let Some(settings) = self.settings.clone().filter(|_| !has_own("--settings")) {
            let file = started.file(self.folder, "claude-hooks.json", settings);
            started.add(["--settings", &file]);
        }
        // It takes every word after it: the last, and one word.
        if let Some(rules) = self.denials.claude() {
            started.add(["--disallowedTools", &rules]);
        }
    }

    fn codex(&self, started: &mut Started) {
        let Some(tools) = self.tools else { return };
        for (field, value) in [("url", tools.address), ("bearer_token_env_var", KEY)] {
            // A string of JSON's is one of TOML's.
            started.add(["-c", &format!("mcp_servers.{TOOLS}.{field}={}", json!(value))]);
        }
    }

    fn opencode(&self, started: &mut Started) {
        // His own stands in the one place there is.
        if self.tools.is_some() && self.config_content.is_none() {
            let server = json!({
                "type": "remote", "enabled": true, "url": format!("{{env:{ADDRESS}}}"),
                "headers": {"Authorization": format!("Bearer {{env:{KEY}}}")},
            });
            let config = json!({"mcp": {TOOLS: server}}).to_string();
            started.variables.push(("OPENCODE_CONFIG_CONTENT", config));
        }
        if let Some(permission) = self.denials.opencode(self.permission) {
            started.variables.push(("OPENCODE_PERMISSION", permission));
        }
    }

    fn gemini(&self, started: &mut Started) {
        if !self.has_system_defaults {
            let mut settings =
                json!({"general": {"enableNotifications": true, "notificationMethod": "osc777"}});
            let mut name = "gemini-defaults.json";
            if self.tools.is_some() {
                name = "gemini-defaults-mcp.json";
                settings["mcpServers"] = json!({TOOLS: {
                    "httpUrl": format!("${{{ADDRESS}}}"),
                    "headers": {"Authorization": format!("Bearer ${{{KEY}}}")},
                }});
            }
            let file = started.file(self.folder, name, settings.to_string());
            started.variables.push(("GEMINI_CLI_SYSTEM_DEFAULTS_PATH", file));
        }
        if let Some((name, policy)) = self.denials.gemini().filter(|_| !self.has_system_policies) {
            let file = started.file(self.folder, &name, policy);
            started.add(["--admin-policy", &file]);
        }
    }
}

impl Started {
    fn add<const N: usize>(&mut self, words: [&str; N]) {
        self.words.extend(words.map(str::to_owned));
    }

    fn file(&mut self, folder: &str, name: &str, text: String) -> String {
        let path = Path::new(folder).join(name).to_string_lossy().into_owned();
        self.files.push(File { path: path.clone(), text });
        path
    }
}

fn conversation(agent: Agent, which: &Conversation) -> Result<Vec<String>, NoConversation> {
    let words: &[&str] = match (which, agent) {
        (Conversation::Named(name), _) => {
            if !is_conversation(agent, name)? {
                return Err(NoConversation::NoName);
            }
            match agent {
                Agent::Codex => &["resume", name],
                Agent::Opencode => &["--session", name],
                _ => &["--resume", name],
            }
        }
        (Conversation::Last, Agent::Codex) => &["resume", "--last"],
        (Conversation::Last, Agent::Gemini) => &["--resume", "latest"],
        (Conversation::Last, _) => &["--continue"],
        (Conversation::Choose, Agent::Codex) => &["resume"],
        (Conversation::Choose, Agent::Claude | Agent::Pi) => &["--resume"],
        (Conversation::New | Conversation::Choose, _) => &[],
    };
    Ok(words.iter().map(|it| it.to_string()).collect())
}

/// Whether `name` is how `agent` calls a conversation. A UUID; opencode's begin with
/// `ses_`. Nothing else is given to a program that would take `-c` for a flag.
pub fn is_conversation(agent: Agent, name: &str) -> Result<bool, NoConversation> {
    let is_uuid = || {
        let parts: Vec<&str> = name.split('-').collect();
        let is_hex = |it: &&str| it.bytes().all(|byte| byte.is_ascii_hexdigit());
        parts.iter().map(|it| it.len()).eq([8, 4, 4, 4, 12]) && parts.iter().all(is_hex)
    };
    let plain = |it: &str| {
        !it.is_empty() && it.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
    };
    match agent {
        Agent::Claude | Agent::Codex => Ok(is_uuid()),
        Agent::Opencode => Ok(name.strip_prefix("ses_").is_some_and(plain)),
        Agent::Pi | Agent::Gemini => Err(NoConversation::NotByName),
    }
}

/// An agent that ran in a pane when Overterm was closed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kept {
    pub agent: Agent,
    pub folder: PathBuf,
    pub had: Had,
}

/// Which conversation it had.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Had {
    Named(String),
    /// None yet: nothing was asked, so there is no log, and its agent finds nothing
    /// under the name that it had.
    Nothing,
    Unknown,
}

/// Whether the person can pick one of its conversations as it starts.
pub fn has_list(agent: Agent) -> bool {
    matches!(agent, Agent::Claude | Agent::Codex | Agent::Pi)
}

/// Which conversation each of them begins with again: its own.
///
/// Where nobody knows which that was, it is the folder's last, if no other agent of
/// the kind was there. Two that go on with the last one both write into it, and the
/// other conversation is lost from sight: there the person picks, or one of them
/// goes on and the others begin anew.
///
/// A name is Claude Code's of now, and of any other the one that it was started with:
/// it may have begun another since. So that one too goes on with the folder's last, and
/// with the one of that name only where others of its kind were.
pub fn restored(kept: &[Kept]) -> Vec<Conversation> {
    let mut taken = HashSet::new();
    let begins = |(at, it): (usize, &Kept)| {
        let is_like_it = |other: &&Kept| {
            let is_there = other.agent == it.agent && other.folder == it.folder;
            is_there && other.had != Had::Nothing
        };
        let mut alike = kept.iter().filter(is_like_it);
        let is_first = alike.next().is_some_and(|first| std::ptr::eq(first, &kept[at]));
        let is_alone = alike.next().is_none();
        match &it.had {
            // A log can't have two that write into it.
            Had::Named(name)
                if (it.agent == Agent::Claude || !is_alone)
                    && is_conversation(it.agent, name) == Ok(true)
                    && taken.insert((it.agent, name.clone())) =>
            {
                Conversation::Named(name.clone())
            }
            Had::Nothing => Conversation::New,
            _ if is_alone => Conversation::Last,
            _ if has_list(it.agent) => Conversation::Choose,
            _ if is_first => Conversation::Last,
            _ => Conversation::New,
        }
    };
    kept.iter().enumerate().map(begins).collect()
}

/// Why what somebody wrote for an agent can't be given to it as words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoWords {
    /// A quote that isn't closed.
    Open(char),
    /// `$(…)` or backquotes: a shell would run it first, and none does here.
    Command,
}

impl fmt::Display for NoWords {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Open(quote) => write!(f, "the quote {quote} isn't closed"),
            Self::Command => f.write_str("a command in $(…) or backquotes isn't run here"),
        }
    }
}

impl std::error::Error for NoWords {}

/// The words of `text`, which a person wrote for an agent as he would in a shell:
/// `--model opus --add-dir ~/work "a b"`.
///
/// Quotes hold a word together, `~` is his folder and `$NAME` what `variable` says of
/// it, in one word whatever is in it. Nothing is run: `;` and `|` are letters. A
/// backslash takes the next letter as it is, but where paths are written with them
/// (`is_windows`).
pub fn words(
    text: &str,
    is_windows: bool,
    variable: impl Fn(&str) -> Option<String>,
) -> Result<Vec<String>, NoWords> {
    let mut words = Vec::new();
    let (mut word, mut quote): (Option<String>, Option<char>) = (None, None);
    let mut letters = text.chars().peekable();
    while let Some(letter) = letters.next() {
        match (quote, letter) {
            (Some(open), _) if open == letter => quote = None,
            (Some('\''), _) => word.get_or_insert_default().push(letter),
            (None, '\'' | '"') => {
                quote = Some(letter);
                word.get_or_insert_default();
            }
            (None, _) if letter.is_whitespace() => words.extend(word.take()),
            (_, '`') => return Err(NoWords::Command),
            (None, '\\') if !is_windows => word.get_or_insert_default().extend(letters.next()),
            (Some(_), '\\') => {
                let is_kept = |next: &char| is_windows || !matches!(next, '"' | '\\' | '$' | '`');
                match letters.peek().is_none_or(is_kept) {
                    true => word.get_or_insert_default().push(letter),
                    false => word.get_or_insert_default().extend(letters.next()),
                }
            }
            (_, '$') => {
                let is_name = |it: &char| it.is_ascii_alphanumeric() || *it == '_';
                let is_braced = letters.peek() == Some(&'{');
                if letters.peek() == Some(&'(') {
                    return Err(NoWords::Command);
                }
                let mut name = String::new();
                if is_braced {
                    letters.next();
                    name.extend(letters.by_ref().take_while(|it| *it != '}'));
                } else {
                    while let Some(it) = letters.next_if(is_name) {
                        name.push(it);
                    }
                }
                let value = if name.is_empty() { Some("$".into()) } else { variable(&name) };
                word.get_or_insert_default().push_str(&value.unwrap_or_default());
            }
            (None, '~')
                if word.is_none()
                    && letters.peek().is_none_or(|it| {
                        *it == '/' || it.is_whitespace() || (is_windows && *it == '\\')
                    }) =>
            {
                word = Some(variable("HOME").unwrap_or_else(|| "~".into()));
            }
            _ => word.get_or_insert_default().push(letter),
        }
    }
    if let Some(quote) = quote {
        return Err(NoWords::Open(quote));
    }
    words.extend(word);
    Ok(words)
}

/// Whether `agent` runs without Overterm's tools though it could have them: somebody
/// started it by hand. `words` are its process's; `is_ours`, whether Overterm started
/// it, which is all there is to go by where the tools are in the environment.
pub fn lacks_tools(agent: Agent, words: &[String], is_ours: bool) -> bool {
    let has = |part: &str| words.iter().any(|it| it.contains(part));
    match agent {
        Agent::Claude => !words.is_empty() && !has("--mcp-config"),
        Agent::Codex => !words.is_empty() && !has(&format!("mcp_servers.{TOOLS}.")),
        Agent::Opencode | Agent::Gemini => !is_ours,
        Agent::Pi => false,
    }
}

/// pi says nothing by itself when its turn is over. This is its own example of how
/// it can.
const PI_SAYS_WHEN_IT_WAITS: &str = r#"// Overterm: tells the terminal when pi is done and waiting (OSC 777).
// Loaded for one launch with -e; written by Overterm, never edited by hand.
export default function (pi: any) {
  pi.on("agent_end", async () => {
    process.stdout.write("\x1b]777;notify;pi;Ready for input\x07");
  });
}
"#;

/// The entries of `text`'s object in the order they stand in, each value as it is
/// written.
pub(crate) fn entries(text: &str) -> Option<Vec<(String, String)>> {
    struct Entries;
    impl<'de> Visitor<'de> for Entries {
        type Value = Vec<(String, String)>;

        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
            f.write_str("an object")
        }

        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
            let mut entries = Vec::new();
            while let Some((name, value)) = map.next_entry::<String, Box<RawValue>>()? {
                entries.push((name, value.get().to_owned()));
            }
            Ok(entries)
        }
    }
    serde_json::Deserializer::from_str(text).deserialize_map(Entries).ok()
}
