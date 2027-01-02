//! The line that brings a program into a container, typed into the pane's own shell:
//! `docker exec`, by the program that the person has. Nothing of the pane's environment
//! goes with it but what is named here, and a key by its name alone, so that it stands in
//! no history and in no list of processes.

use overterm_activity::agent::Agent;
use overterm_agents::denials::Denials;
use overterm_agents::isolation::own_sandbox;
use overterm_agents::start::{Conversation, NotStarted, Start, Started, Tools, words};
use overterm_command_line::typed::Shell;

use crate::Error;
use crate::spec::{HOME, TOOLS};

/// The pane's key for Overterm's server for agents.
pub const KEY: &str = "OVERTERM_MCP_TOKEN";

/// What an agent in a container is started with.
#[derive(Debug, Clone, Default)]
pub struct Wanted<'a> {
    pub conversation: Conversation,
    pub mode: Option<&'a str>,
    /// As the person wrote it, in Settings and for this one.
    pub arguments: &'a str,
    /// Where Overterm's tools are, called from inside; the file by its path inside.
    pub tools: Option<Tools<'a>>,
    pub denials: Denials,
}

/// The agent's own line, for the container's `bash`.
pub fn agent(agent: Agent, wanted: Wanted) -> Result<String, Error> {
    // His words are read for that computer: `~` is its home folder, and no variable of
    // this one is filled in.
    let home = |name: &str| (name == "HOME").then(|| HOME.to_owned());
    let his = words(wanted.arguments, false, home);
    let his =
        his.map_err(|why| Error(format!("The arguments in Settings can’t be read: {why}.")))?;
    let (mode, mut words) = codex_sandbox(agent, wanted.mode, &his);
    words.extend(his);
    let Wanted { conversation, tools, denials, .. } = wanted;
    let start = Start { conversation, mode, words, tools, denials, ..Start::default() };
    let started = start.of(agent).map_err(|why: NotStarted| Error(why.to_string()))?;
    let Started { program, words, variables, files, .. } = started;
    // They would be written here, where it can't read them, and may be what refuses it
    // something.
    if !files.is_empty() {
        return Err(Error(format!("{} needs files that a container isn’t given.", agent.name())));
    }
    let variables: Vec<_> = variables.iter().map(|(name, value)| (*name, value.as_str())).collect();
    let line = Shell::Posix.line(&variables, program, &words);
    line.ok_or_else(|| Error::new("Its arguments can’t be written in one line."))
}

/// Codex' own sandbox needs what the container is refused, so none of its commands would
/// run: the container is the one that holds it there. How it asks stays as it was chosen,
/// and so does a sandbox that only reads, or one that the person chose in his own words.
fn codex_sandbox<'a>(
    agent: Agent,
    mode: Option<&'a str>,
    his: &[String],
) -> (Option<&'a str>, Vec<String>) {
    let all = |words: &[&str]| words.iter().map(|it| (*it).to_owned()).collect();
    match mode {
        _ if agent != Agent::Codex || own_sandbox(agent, his).is_some() => (mode, Vec::new()),
        Some("read-only" | "untrusted") => (mode, Vec::new()),
        Some("auto") => {
            (None, all(&["--sandbox", "danger-full-access", "--ask-for-approval", "on-request"]))
        }
        _ => (mode, all(&["--sandbox", "danger-full-access"])),
    }
}

/// Which container, and what goes into it with a program.
#[derive(Debug, Clone)]
pub struct Way<'a> {
    /// The engine, as `DOCKER_HOST` has it. Always said: the shell that reads the line may
    /// have another, with a container of the same name.
    pub engine: &'a str,
    pub container: &'a str,
    /// Where it begins, a path of the worktree's.
    pub folder: &'a str,
    /// What is no secret, with its value.
    pub variables: &'a [(&'a str, &'a str)],
    /// What stands in the pane's environment, by its name alone.
    pub named: &'a [&'a str],
}

/// What runs `line` in the container, for a `shell` here. None: it can't be written there.
pub fn enters(shell: Shell, way: &Way, line: &str) -> Option<String> {
    let mut words: Vec<String> = ["exec", "-it", "-w", way.folder].map(str::to_owned).into();
    let terminal =
        [("TERM", "xterm-256color"), ("TERM_PROGRAM", "ghostty"), ("COLORTERM", "truecolor")];
    for (name, value) in terminal.iter().chain(way.variables) {
        words.extend(["-e".to_owned(), format!("{name}={value}")]);
    }
    for name in way.named {
        words.extend(["-e".to_owned(), (*name).to_owned()]);
    }
    words.extend([way.container, "bash", "-lc", line].map(str::to_owned));
    shell.line(&[("DOCKER_HOST", way.engine)], "docker", &words)
}

/// Where a pane's file for Claude Code is inside.
pub fn config(tag: &str) -> String {
    format!("{TOOLS}/{tag}.json")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn codex(mode: Option<&str>, arguments: &str) -> String {
        agent(Agent::Codex, Wanted { mode, arguments, ..Wanted::default() }).unwrap()
    }

    #[test]
    fn codex_asks_as_it_was_told_and_the_container_holds_it() {
        assert_eq!(codex(None, ""), "codex --sandbox danger-full-access");
        assert_eq!(
            codex(Some("auto"), ""),
            "codex --sandbox danger-full-access --ask-for-approval on-request"
        );
        // One that only reads isn't widened.
        assert_eq!(codex(Some("read-only"), ""), "codex --sandbox read-only");
        assert!(codex(Some("untrusted"), "").starts_with("codex --sandbox read-only"));
        assert_eq!(codex(None, "-s read-only"), "codex -s read-only");
    }

    #[test]
    fn claude_has_its_tools_by_a_file_inside_and_none_from_here() {
        let config = config("ab12");
        let tools = Tools { address: "http://egress:8765/mcp/ab12", config: &config };
        let wanted = Wanted {
            conversation: Conversation::Last,
            arguments: "--add-dir ~/x --model $ANTHROPIC_MODEL",
            tools: Some(tools),
            ..Wanted::default()
        };
        let line = agent(Agent::Claude, wanted).unwrap();
        assert!(line.starts_with("claude --continue --add-dir /home/agent/x --model ''"), "{line}");
        assert!(line.contains("--mcp-config /home/agent/.overterm/mcp/ab12.json"), "{line}");
        assert!(!line.contains("--settings"), "{line}");
        assert!(agent(Agent::Pi, Wanted::default()).is_err());
        let open = Wanted { arguments: "'open", ..Wanted::default() };
        assert!(agent(Agent::Claude, open).is_err());
    }

    #[test]
    fn it_is_entered_by_exec_with_the_key_by_its_name() {
        let way = Way {
            engine: "unix:///Users/me/.docker/run/docker.sock",
            container: "overterm-preview-shop-x",
            folder: "/Users/me/my work/x",
            variables: &[("OVERTERM_MCP_URL", "http://egress:8765/mcp/ab12")],
            named: &[KEY],
        };
        let line = enters(Shell::Posix, &way, "claude --model 'a b'").unwrap();
        assert_eq!(
            line,
            "DOCKER_HOST=unix:///Users/me/.docker/run/docker.sock docker exec -it \
             -w '/Users/me/my work/x' -e TERM=xterm-256color -e TERM_PROGRAM=ghostty \
             -e COLORTERM=truecolor -e OVERTERM_MCP_URL=http://egress:8765/mcp/ab12 \
             -e OVERTERM_MCP_TOKEN overterm-preview-shop-x bash -lc 'claude --model '\\''a b'\\'''"
        );
        assert!(enters(Shell::Fish, &way, "a").unwrap().starts_with("DOCKER_HOST="));
    }
}
