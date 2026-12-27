//! The coding agents Overterm knows, and which a process is.

use crate::text::file_name;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Agent {
    Claude,
    Codex,
    Opencode,
    Pi,
    Gemini,
}

impl Agent {
    pub const ALL: [Self; 5] = [Self::Claude, Self::Codex, Self::Opencode, Self::Pi, Self::Gemini];

    /// Its program, and what is typed to start it.
    pub fn command(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Opencode => "opencode",
            Self::Pi => "pi",
            Self::Gemini => "gemini",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Claude => "Claude",
            Self::Codex => "Codex",
            Self::Opencode => "opencode",
            Self::Pi => "pi",
            Self::Gemini => "Gemini",
        }
    }

    /// As a heading says it.
    pub fn product(self) -> &'static str {
        match self {
            Self::Claude => "Claude Code",
            Self::Gemini => "Gemini CLI",
            other => other.name(),
        }
    }

    /// What picks its last conversation in a folder up again.
    pub fn resume_command(self) -> &'static str {
        match self {
            Self::Claude => "claude --continue",
            Self::Codex => "codex resume --last",
            Self::Opencode => "opencode --continue",
            Self::Pi => "pi --continue",
            Self::Gemini => "gemini --resume latest",
        }
    }

    fn with_command(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|agent| agent.command() == name)
    }

    /// By the name of a process. Gemini runs as `node` and is known by its
    /// script alone.
    pub fn of_process(name: &str) -> Option<Self> {
        let name = name.strip_suffix(".exe").unwrap_or(name);
        Self::with_command(name).filter(|agent| *agent != Self::Gemini)
    }

    /// By a command line: its first word's file, or the script that `node`
    /// runs, past its flags. A word may hold several.
    pub fn of_arguments<S: AsRef<str>>(arguments: &[S]) -> Option<Self> {
        let mut words = arguments
            .iter()
            .flat_map(|word| word.as_ref().split(' '))
            .filter(|word| !word.is_empty());
        let program = file_name(words.next()?);
        let program = program.strip_suffix(".exe").unwrap_or(program);
        if let Some(agent) = Self::with_command(program) {
            return Some(agent);
        }
        if !matches!(program, "bun" | "deno") && !program.starts_with("node") {
            return None;
        }
        Self::of_script(words.find(|word| !word.starts_with('-'))?)
    }

    fn of_script(script: &str) -> Option<Self> {
        let name = file_name(script);
        let name = [".js", ".mjs", ".cjs", ".ts"]
            .iter()
            .find_map(|ending| name.strip_suffix(ending))
            .unwrap_or(name);
        if let Some(agent) = Self::with_command(name) {
            return Some(agent);
        }
        let script = script.replace('\\', "/");
        [
            ("/@google/gemini-cli/", Self::Gemini),
            ("/gemini-cli/bundle/", Self::Gemini),
            ("/@mariozechner/pi-coding-agent/", Self::Pi),
            ("/@openai/codex/", Self::Codex),
            ("/@anthropic-ai/claude-code/", Self::Claude),
            ("/opencode-ai/", Self::Opencode),
        ]
        .into_iter()
        .find_map(|(package, agent)| script.contains(package).then_some(agent))
    }

    /// The conversation a command line picks up again, by its id: `--resume`
    /// and `-r`, opencode's `--session` and `-s`. Nothing that isn't an id.
    pub(crate) fn resumed(self, arguments: &[String]) -> Option<String> {
        if self == Self::Opencode {
            return arguments.iter().enumerate().find_map(|(at, word)| {
                let id = match word.as_str() {
                    "--session" | "-s" => arguments.get(at + 1)?,
                    other => other.strip_prefix("--session=")?,
                };
                let rest = id.strip_prefix("ses_")?;
                let plain = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
                (!rest.is_empty() && rest.bytes().all(plain)).then(|| id.to_owned())
            });
        }
        let flag = arguments.iter().position(|word| word == "--resume" || word == "-r")?;
        let id = arguments.get(flag + 1)?;
        let plain = |byte: u8| byte.is_ascii_hexdigit() || byte == b'-';
        (!id.is_empty() && id.bytes().all(plain)).then(|| id.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_agent_is_known_by_its_program_or_its_script() {
        for (line, agent) in [
            ("claude --resume 1a-2b", Some(Agent::Claude)),
            ("/opt/homebrew/bin/codex exec", Some(Agent::Codex)),
            ("node /opt/homebrew/bin/gemini", Some(Agent::Gemini)),
            (
                "/usr/local/bin/node --max-old-space-size=8192 /x/@google/gemini-cli/bundle/gemini.js",
                Some(Agent::Gemini),
            ),
            ("node /x/node_modules/@mariozechner/pi-coding-agent/dist/cli.js", Some(Agent::Pi)),
            ("node server.js", None),
            ("vim claude", None),
            ("", None),
        ] {
            assert_eq!(Agent::of_arguments(&[line]), agent, "{line}");
        }
        assert_eq!(Agent::of_process("claude"), Some(Agent::Claude));
        assert_eq!(Agent::of_process("gemini"), None);
        assert_eq!(Agent::of_process("codex.exe"), Some(Agent::Codex));
    }

    #[test]
    fn only_an_id_is_taken_for_a_conversation() {
        let resumed = |agent: Agent, line: &str| {
            agent.resumed(&line.split(' ').map(str::to_owned).collect::<Vec<_>>())
        };
        let id = "0f1e2d3c-aaaa-bbbb-cccc-0123456789ab";
        assert_eq!(resumed(Agent::Claude, &format!("claude -r {id}")).as_deref(), Some(id));
        assert_eq!(resumed(Agent::Claude, "claude --resume --verbose"), None);
        assert_eq!(resumed(Agent::Claude, "claude --resume"), None);
        let session = Some("ses_a1".to_owned());
        assert_eq!(resumed(Agent::Opencode, "opencode -s ses_a1"), session);
        assert_eq!(resumed(Agent::Opencode, "opencode --session=ses_a1"), session);
        assert_eq!(resumed(Agent::Opencode, "opencode --session=../x"), None);
    }
}
