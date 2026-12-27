//! What a process is to the agent or the pane it runs under.

use crate::text::{count, file_name};

/// Read from its name and its masked command line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Role {
    /// An MCP server: `mcp` is a word of its command line.
    Mcp,
    /// A shell run for one command, as an agent's tool runs it.
    Shell,
    /// It listens on TCP.
    Server,
    /// A build or a test run.
    Build,
    Other,
}

impl Role {
    pub const ALL: [Self; 5] = [Self::Mcp, Self::Shell, Self::Server, Self::Build, Self::Other];

    /// In an agent's row: `2 MCP`, `1 shell`.
    pub fn counted(self, number: usize) -> String {
        match self {
            Self::Mcp => format!("{number} MCP"),
            Self::Shell => count(number, "shell", "shells"),
            Self::Server => count(number, "server", "servers"),
            Self::Build => count(number, "build", "builds"),
            Self::Other => count(number, "other", "others"),
        }
    }

    pub fn of(name: &str, command: Option<&str>, listens: bool) -> Self {
        let role = Self::quiet(name, command.unwrap_or(""));
        match role {
            Self::Build | Self::Other if listens => Self::Server,
            role => role,
        }
    }

    fn quiet(name: &str, command: &str) -> Self {
        // An app's helper has kilobytes of flags: what it is stands before
        // them.
        let command = &command[..command.floor_char_boundary(4_096)];
        if is_mcp(name) || (mentions_mcp(command) && command.split(' ').any(is_mcp)) {
            return Self::Mcp;
        }
        let words: Vec<&str> = command.split(' ').filter(|word| !word.is_empty()).take(4).collect();
        let name = program(name);
        let base = words.first().map_or(name, |first| program(file_name(first)));
        let rest = words.get(1..).unwrap_or(&[]);
        if (is_shell(name) || is_shell(base))
            && rest.iter().any(|word| matches!(*word, "-c" | "-lc" | "-ic" | "-cl"))
        {
            Self::Shell
        } else if is_build(name, base, rest) {
            Self::Build
        } else {
            Self::Other
        }
    }
}

fn program(name: &str) -> &str {
    name.strip_suffix(".exe").unwrap_or(name)
}

pub(crate) fn is_shell(name: &str) -> bool {
    matches!(program(name), "zsh" | "bash" | "sh" | "dash" | "fish" | "ksh" | "pwsh" | "powershell")
}

/// One pass over the bytes, since most command lines have no such word.
fn mentions_mcp(command: &str) -> bool {
    let has = |word: &[u8]| {
        command.as_bytes().windows(word.len()).any(|part| part.eq_ignore_ascii_case(word))
    };
    has(b"mcp") || has(b"modelcontextprotocol")
}

fn is_mcp(word: &str) -> bool {
    let word = word.to_lowercase();
    word.contains("@modelcontextprotocol/")
        || word.contains("mcp-server")
        || word.split(|c: char| !c.is_alphanumeric()).any(|part| part == "mcp")
}

fn is_build(name: &str, base: &str, rest: &[&str]) -> bool {
    let any = |names: &[&str]| names.contains(&name) || names.contains(&base);
    if any(&["cargo", "xcodebuild", "pytest"]) || name == "swift-build" {
        return true;
    }
    if any(&["npm", "pnpm", "yarn", "bun"]) {
        return matches!(rest, ["test", ..] | ["run", "test", ..]);
    }
    match base {
        "swift" => matches!(rest, ["build" | "test", ..]),
        "go" => matches!(rest, ["test", ..]),
        _ => base.starts_with("python") && matches!(rest, ["-m", "pytest", ..]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_role_is_read_from_the_first_words() {
        let helper = format!("fake-helper {} mcp", "--flag=x ".repeat(600));
        for (name, command, listens, role) in [
            ("node", "npx -y @modelcontextprotocol/server-fake", false, Role::Mcp),
            ("node", "npx @ModelContextProtocol/server-fake", false, Role::Mcp),
            ("node", "node /opt/acme/@playwright/mcp/cli.js", true, Role::Mcp),
            ("node", "node mcpherson.js", false, Role::Other),
            ("zsh", "/bin/zsh -c pnpm dev", false, Role::Shell),
            ("zsh", "-zsh", false, Role::Other),
            ("bash.exe", "bash.exe -c ls", false, Role::Shell),
            ("acme", "acme serve", true, Role::Server),
            ("node", "pnpm test", false, Role::Build),
            ("node", "npm run test", false, Role::Build),
            ("swift-build", "swift-build", false, Role::Build),
            ("cargo", "cargo build", false, Role::Build),
            ("cargo", "cargo run", true, Role::Server),
            ("python3", "python3 -m pytest", false, Role::Build),
            ("fake-helper", &helper, false, Role::Other),
        ] {
            assert_eq!(Role::of(name, Some(command), listens), role, "{command}");
        }
        assert_eq!(Role::of("codex", None, false), Role::Other);
    }

    #[test]
    fn roles_are_counted_in_words() {
        assert_eq!(Role::Mcp.counted(12), "12 MCP");
        assert_eq!(Role::Shell.counted(1), "1 shell");
        assert_eq!(Role::Build.counted(3), "3 builds");
    }
}
