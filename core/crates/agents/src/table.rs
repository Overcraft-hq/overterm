//! Settings ▸ Agents' table (Swift's `AgentCapabilities`, AGT-N7): what each agent
//! gets from Overterm, side by side, made from the starts themselves ([`Start::of`],
//! with and without the bridge, with every guard) so that the table can't say what a
//! start doesn't do.

use overterm_activity::agent::Agent;

use crate::denials::Denials;
use crate::guards::{self, Keeps, Kind};
use crate::isolation::{self, System};
use crate::start::{Start, Started, Tools, modes};

/// What a start of each agent would go by now.
#[derive(Debug, Clone)]
pub struct Facts<'a> {
    /// The person's own words for it, from Settings.
    pub words: Vec<String>,
    /// Its permission mode, as settings.json has it.
    pub mode: Option<&'a str>,
    /// Whether the bridge serves now.
    pub serving: bool,
    /// Claude Code is told of its hooks (`agents.hooks`).
    pub hooks: Option<String>,
    /// The guards switched on in Settings.
    pub guards: Vec<Kind>,
    /// Terraform's write guard is on.
    pub terraform: bool,
    pub has_system_defaults: bool,
    pub has_system_policies: bool,
    /// Where a start's files go.
    pub folder: &'a str,
    pub system: System,
}

/// One agent's row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub agent: Agent,
    /// What a start runs, for the caller's shell to say as a line.
    pub started: Started,
    /// Each fact by its label, in order.
    pub facts: Vec<(&'static str, String)>,
}

/// Where a pane's tools are said, in its environment: the table is no pane's.
const TOOLS: Tools<'static> =
    Tools { address: "$OVERTERM_MCP_URL", config: "$OVERTERM_MCP_CONFIG" };

impl Facts<'_> {
    fn start(&self, tools: bool, denials: Denials) -> Start<'_> {
        Start {
            mode: self.mode,
            words: self.words.clone(),
            tools: tools.then_some(TOOLS),
            settings: self.hooks.clone(),
            denials,
            folder: self.folder,
            has_system_defaults: self.has_system_defaults,
            has_system_policies: self.has_system_policies,
            ..Start::default()
        }
    }

    fn denials(&self) -> Denials {
        guards::denials(&self.guards, true).after(self.terraform.then(guards::terraform))
    }
}

/// Every agent's row, in the order the app lists them.
pub fn rows(facts: &Facts) -> Vec<Row> {
    Agent::ALL.into_iter().filter_map(|agent| row(agent, facts)).collect()
}

/// One agent's row; None where it can't be started at all with these words.
pub fn row(agent: Agent, facts: &Facts) -> Option<Row> {
    let started = facts.start(facts.serving, facts.denials()).of(agent).ok()?;
    let with = facts.start(true, Denials::default()).of(agent).ok()?;
    let without = facts.start(false, Denials::default()).of(agent).ok()?;
    let bridge = match added(&with, &without) {
        Some(how) if facts.serving => format!("Yes — {how}"),
        Some(how) => format!("Yes — {how} (not now: the bridge isn't serving)"),
        None if agent == Agent::Gemini && facts.has_system_defaults => {
            "No — a Gemini system defaults file is installed, and Overterm doesn't replace it"
                .into()
        }
        None => "No — nothing it takes for one start".into(),
    };
    let waiting = waiting(agent, &without);
    let inbox = match agent {
        Agent::Claude | Agent::Codex | Agent::Gemini => {
            "Yes — its choices as buttons, or a reply typed"
        }
        Agent::Opencode | Agent::Pi => "A reply typed — its choices aren't read",
    };
    let guards = guarded(agent, facts);
    let isolation = match isolation::offered(agent) {
        Err(why) => format!("No — {why}"),
        Ok(()) => match isolation::refused(agent, facts.system, None, &facts.words) {
            None => "Yes — its own sandbox, when New Task's Isolation asks for it".into(),
            Some(not) => format!("Not with these arguments — {}", not.why),
        },
    };
    let mode = match modes(agent) {
        [] => "Its program takes none for one start".to_owned(),
        all => {
            let chosen = all.iter().find(|it| Some(it.name) == facts.mode).unwrap_or(&all[0]);
            chosen.label.to_owned()
        }
    };
    let facts = vec![
        ("Overterm's tools", bridge),
        ("Says it's waiting", waiting),
        ("Answered from the Inbox", inbox.to_owned()),
        ("Command guards", guards),
        ("Isolation", isolation),
        ("Permission mode", mode),
    ];
    Some(Row { agent, started, facts })
}

/// How Overterm learns that it waits: a switch the start turns on, else its own
/// signal, else the screen read.
fn waiting(agent: Agent, started: &Started) -> String {
    let variable = started.variables.iter().find(|it| it.0 == "GEMINI_CLI_SYSTEM_DEFAULTS_PATH");
    let notify = started.files.iter().any(|it| it.path.ends_with("pi-notify.ts"));
    match agent {
        Agent::Claude => "its own OSC 777 notification".into(),
        Agent::Codex => "its own OSC 9 notification".into(),
        Agent::Gemini if variable.is_some() => {
            "OSC 777, turned on for the start (GEMINI_CLI_SYSTEM_DEFAULTS_PATH)".into()
        }
        Agent::Pi if notify => "OSC 777, from an extension given to the start (-e)".into(),
        _ => "Nothing sent — Overterm reads its question off the screen".into(),
    }
}

/// What the guards on in Settings do for it.
fn guarded(agent: Agent, facts: &Facts) -> String {
    let denials = facts.denials();
    let word = match guards::keeps(agent, facts.has_system_policies) {
        Keeps::Rules => "Guarded",
        Keeps::RulesItSays => "Guarded, unverified",
        Keeps::None => "Not possible",
    };
    let why = match agent {
        Agent::Codex | Agent::Pi => format!("{} has no per-command deny", agent.name()),
        Agent::Gemini if facts.has_system_policies => {
            "Gemini CLI reads an administrator's policies here and no others".into()
        }
        _ if denials.what().is_empty() => "none is switched on".into(),
        _ => denials.what(),
    };
    format!("{word} — {why}")
}

/// What `with` adds over `without`, named: a variable by its name, else the first of
/// the words added.
fn added(with: &Started, without: &Started) -> Option<String> {
    let names = with.variables.iter().filter(|it| !without.variables.contains(it));
    if let Some((name, _)) = names.into_iter().next() {
        return Some((*name).to_owned());
    }
    let extra = with.words.strip_prefix(&without.words[..]).unwrap_or(&with.words);
    extra.first().cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts() -> Facts<'static> {
        Facts {
            words: Vec::new(),
            mode: None,
            serving: true,
            hooks: None,
            guards: vec![Kind::MassKill, Kind::ForcePush],
            terraform: false,
            has_system_defaults: false,
            has_system_policies: false,
            folder: "/tmp/overterm",
            system: System::Mac,
        }
    }

    fn fact(row: &Row, label: &str) -> String {
        row.facts.iter().find(|it| it.0 == label).map(|it| it.1.clone()).unwrap_or_default()
    }

    #[test]
    fn a_row_for_every_agent_made_from_its_start() {
        let mut facts = facts();
        facts.words = vec!["--model".into(), "opus".into()];
        let rows = rows(&facts);
        assert_eq!(rows.len(), Agent::ALL.len());
        let claude = &rows[0];
        assert_eq!(claude.agent, Agent::Claude);
        assert_eq!(claude.started.program, "claude");
        assert!(claude.started.words.starts_with(&["--model".into(), "opus".into()]), "his first");
        assert_eq!(fact(claude, "Overterm's tools"), "Yes — --mcp-config");
        assert!(fact(claude, "Command guards").starts_with("Guarded, unverified — "));
    }

    #[test]
    fn pi_gets_no_bridge_and_no_guard_nor_does_codex_a_guard() {
        let facts = facts();
        let pi = row(Agent::Pi, &facts).unwrap();
        assert_eq!(fact(&pi, "Overterm's tools"), "No — nothing it takes for one start");
        assert_eq!(fact(&pi, "Command guards"), "Not possible — pi has no per-command deny");
        let codex = row(Agent::Codex, &facts).unwrap();
        assert!(fact(&codex, "Command guards").starts_with("Not possible"));
        assert_eq!(fact(&codex, "Overterm's tools"), "Yes — -c");
        let opencode = row(Agent::Opencode, &facts).unwrap();
        assert_eq!(fact(&opencode, "Overterm's tools"), "Yes — OPENCODE_CONFIG_CONTENT");
        assert!(fact(&opencode, "Isolation").starts_with("No — "));
    }

    #[test]
    fn the_bridge_not_serving_is_said() {
        let mut facts = facts();
        facts.serving = false;
        let claude = row(Agent::Claude, &facts).unwrap();
        assert!(fact(&claude, "Overterm's tools").ends_with("(not now: the bridge isn't serving)"));
        assert!(!claude.started.words.contains(&"--mcp-config".to_owned()));
        facts.has_system_defaults = true;
        let gemini = row(Agent::Gemini, &facts).unwrap();
        assert!(fact(&gemini, "Overterm's tools").contains("system defaults file"));
        assert!(fact(&gemini, "Says it's waiting").starts_with("Nothing sent"));
    }
}
