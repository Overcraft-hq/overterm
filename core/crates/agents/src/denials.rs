//! The commands that an agent is refused for one start, as each of them takes such a
//! rule. Several guards may refuse something: Terraform's writes, a push that
//! overwrites, a kill by name.
//!
//! It holds an agent off, and is no wall: a script, `bash -c` or `make` gets around
//! every one of these rules. The sandbox is the limit.

use overterm_activity::agent::Agent;
use serde_json::json;

use crate::start::entries;

/// What several guards refuse together.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Denials(Vec<Guard>);

/// What one guard refuses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Guard {
    /// In a file's name: `terraform`.
    pub name: &'static str,
    /// In a sentence that says of them that they aren't blocked: `Terraform's writes`.
    pub what: String,
    /// `Bash(pkill:*)`: a beginning that ends at a word, or `*` for anything.
    pub claude: Vec<String>,
    /// `pkill*`: a whole command, `*` for anything.
    pub opencode: Vec<String>,
    pub gemini: Vec<Refused>,
}

/// A command as Gemini CLI's policy has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// By its beginning, up to a word's end.
    Beginning(Vec<String>),
    /// By an expression, from its first letter on.
    Expression(String),
}

impl FromIterator<Guard> for Denials {
    fn from_iter<I: IntoIterator<Item = Guard>>(guards: I) -> Self {
        Self(guards.into_iter().collect())
    }
}

impl Denials {
    /// With what `guard` refuses first, where there is one.
    #[must_use]
    pub fn after(mut self, guard: Option<Guard>) -> Self {
        self.0.splice(..0, guard);
        self
    }

    /// `Terraform's writes, git force-push and docker prune`.
    pub fn what(&self) -> String {
        let all: Vec<&str> = self.0.iter().map(|it| it.what.as_str()).collect();
        match &all[..] {
            [others @ .., last] if !others.is_empty() => {
                format!("{} and {last}", others.join(", "))
            }
            _ => all.concat(),
        }
    }

    /// That `agent` isn't refused what it should be, for it takes no such rule.
    /// `has_policies`: an administrator's are there for Gemini CLI, which then reads
    /// no others.
    pub(crate) fn unguarded(&self, agent: Agent, has_policies: bool) -> Option<String> {
        let what = self.what();
        let why = match agent {
            Agent::Codex | Agent::Pi => format!("{} has no per-command deny", agent.name()),
            Agent::Gemini if has_policies => {
                "Gemini CLI reads an administrator's policies here and no others".into()
            }
            Agent::Claude | Agent::Opencode | Agent::Gemini => return None,
        };
        (!self.0.is_empty()).then(|| format!("{why}: {what} aren't blocked for this launch"))
    }

    /// Claude Code's `--disallowedTools`, in one word.
    pub(crate) fn claude(&self) -> Option<String> {
        let rules = self.0.iter().flat_map(|it| &it.claude).map(String::as_str);
        let rules: Vec<&str> = rules.collect();
        (!rules.is_empty()).then(|| rules.join(","))
    }

    /// opencode's `OPENCODE_PERMISSION`. The last rule that fits a command counts, so
    /// these come after `his`, which the pane has there already.
    pub(crate) fn opencode(&self, his: Option<&str>) -> Option<String> {
        let ours: Vec<&String> = self.0.iter().flat_map(|it| &it.opencode).collect();
        if ours.is_empty() {
            return None;
        }
        let mut others = his.and_then(entries).unwrap_or_default();
        let bash = others.iter().position(|(name, _)| name == "bash").map(|at| others.remove(at).1);
        // One word for every command, or a rule for each.
        let bash = bash.map_or_else(Vec::new, |it| match it.starts_with('"') {
            true => vec![("*".to_owned(), it)],
            false => entries(&it).unwrap_or_default(),
        });
        let bash = bash.into_iter().filter(|(name, _)| !ours.contains(&name));
        let ours = ours.iter().map(|it| (it.to_string(), "\"deny\"".to_owned()));
        others.push(("bash".into(), object(bash.chain(ours))));
        Some(object(others))
    }

    /// Gemini CLI's policy: its file's name and what is in it.
    pub(crate) fn gemini(&self) -> Option<(String, String)> {
        let guards: Vec<&Guard> = self.0.iter().filter(|it| !it.gemini.is_empty()).collect();
        if guards.is_empty() {
            return None;
        }
        let names: Vec<&str> = guards.iter().map(|it| it.name).collect();
        let mut text = String::from(
            "# Overterm: commands denied for this launch (--admin-policy). Written by Overterm.\n",
        );
        for guard in guards {
            text += &format!("\n# {}\n", guard.what.replace('\n', " "));
            for refused in &guard.gemini {
                let rule = match refused {
                    Refused::Beginning(all) => {
                        let all: Vec<String> = all.iter().map(|it| quoted(it)).collect();
                        format!("commandPrefix = [{}]", all.join(", "))
                    }
                    Refused::Expression(it) => format!("commandRegex = {}", quoted(it)),
                };
                text += &format!(
                    "[[rule]]\ntoolName = \"run_shell_command\"\n{rule}\n\
                     decision = \"deny\"\npriority = 900\n\n"
                );
            }
        }
        Some((format!("gemini-{}-deny.toml", names.join("-")), text))
    }
}

/// JSON's object of values that are JSON already, in this order.
fn object(entries: impl IntoIterator<Item = (String, String)>) -> String {
    let entries = entries.into_iter().map(|(name, value)| format!("{}:{value}", json!(name)));
    format!("{{{}}}", entries.collect::<Vec<_>>().join(","))
}

/// A string of TOML's: as it is where it can be, for a backslash is one then.
fn quoted(text: &str) -> String {
    match text.contains(['\'', '\n']) {
        true => json!(text).to_string(),
        false => format!("'{text}'"),
    }
}
