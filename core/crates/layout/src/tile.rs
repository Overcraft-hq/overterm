//! What a tab's icon says: the agent, the program its panes run, or what the
//! tab is — a server, another machine, a container. Shape carries that faster
//! than the title does, and the title is often cut short anyway.
//!
//! Read from what the shell said it runs, never from the processes.

use overterm_command_line as line;

use crate::color::Tint;

/// What is drawn on a tile: nobody's logo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Glyph {
    Symbol(Symbol),
    /// A language's two letters.
    Letters(&'static str),
}

/// The pictures there are; whoever draws the strip has one for each.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Symbol {
    Branch,
    Braces,
    Chevron,
    Code,
    Columns,
    Container,
    Cube,
    Database,
    Diamond,
    Download,
    Flask,
    Globe,
    Hammer,
    Helm,
    Page,
    Pencil,
    Pi,
    Pod,
    Pulse,
    Spark,
    Stack,
}

/// A coding agent: known command line tools, not a slot for plugins.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Agent {
    Claude,
    Codex,
    Opencode,
    Pi,
    Gemini,
}

impl Agent {
    /// The agent a command line starts: behind `env` and the like, in any of
    /// its commands.
    pub fn of(command: &str) -> Option<Self> {
        line::commands(command).iter().find_map(|it| Self::tool(&it.tool))
    }

    /// The agent that a command line starts as the person who typed it: one behind
    /// `sudo` runs as another, and what he has isn't its to read.
    pub fn of_the_person(command: &str) -> Option<Self> {
        const OTHERS: [&str; 4] = ["sudo", "doas", "su", "runuser"];
        let commands = line::commands(command);
        let started = commands.iter().find(|it| Self::tool(&it.tool).is_some())?;
        let as_other = started.wrappers.iter().any(|it| OTHERS.contains(&it.as_str()));
        Self::tool(&started.tool).filter(|_| !as_other)
    }

    /// Whether it reads a picture from the clipboard itself, at a key of its own.
    pub fn takes_a_picture(self) -> bool {
        self != Self::Opencode
    }

    fn tool(tool: &str) -> Option<Self> {
        Some(match tool {
            "claude" => Self::Claude,
            "codex" => Self::Codex,
            "opencode" => Self::Opencode,
            "pi" => Self::Pi,
            "gemini" => Self::Gemini,
            _ => return None,
        })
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

    fn symbol(self) -> Symbol {
        match self {
            Self::Claude => Symbol::Spark,
            Self::Codex => Symbol::Code,
            Self::Opencode => Symbol::Braces,
            Self::Pi => Symbol::Pi,
            Self::Gemini => Symbol::Diamond,
        }
    }
}

/// A program as its tile shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Program {
    pub name: &'static str,
    pub glyph: Glyph,
    pub tint: Tint,
}

const TESTS: Program =
    Program { name: "Tests", glyph: Glyph::Symbol(Symbol::Flask), tint: Tint::Pink };

const TEST_TOOLS: &[&str] = &[
    "pytest",
    "jest",
    "vitest",
    "rspec",
    "phpunit",
    "ctest",
    "playwright",
    "cypress",
    "mocha",
    "ava",
    "tox",
    "nox",
    "bats",
    "gotestsum",
];

/// Tools whose own word or script may be a test run.
const RUNNERS: &[&str] = &[
    "node", "npm", "npx", "pnpm", "yarn", "bun", "bunx", "deno", "python", "uv", "poetry", "go",
    "cargo", "make", "just", "swift", "gradle", "gradlew", "mvn", "mvnw", "dotnet", "rake",
    "rails", "bundle", "mix", "bazel", "zig",
];

const fn symbol(name: &'static str, glyph: Symbol, tint: Tint) -> Program {
    Program { name, glyph: Glyph::Symbol(glyph), tint }
}

const fn letters(name: &'static str, glyph: &'static str, tint: Tint) -> Program {
    Program { name, glyph: Glyph::Letters(glyph), tint }
}

const PROGRAMS: &[(Program, &[&str])] = &[
    (symbol("Vim", Symbol::Pencil, Tint::Green), &["vim", "nvim", "vi", "view", "vimdiff"]),
    (
        symbol("Editor", Symbol::Pencil, Tint::Blue),
        &["nano", "emacs", "hx", "helix", "micro", "kak", "pico"],
    ),
    (
        letters("Node", "Js", Tint::Green),
        &["node", "npm", "npx", "pnpm", "yarn", "tsx", "ts-node", "vite", "next"],
    ),
    (letters("Bun", "Bn", Tint::Pink), &["bun", "bunx"]),
    (letters("Deno", "De", Tint::Gray), &["deno"]),
    (
        letters("Python", "Py", Tint::Blue),
        &["python", "ipython", "pip", "uv", "poetry", "jupyter", "uvicorn", "gunicorn", "flask"],
    ),
    (letters("Go", "Go", Tint::Cyan), &["go", "air", "dlv"]),
    (letters("Rust", "Rs", Tint::Purple), &["cargo", "rustc", "bacon"]),
    (letters("Ruby", "Rb", Tint::Pink), &["ruby", "irb", "rails", "bundle", "rake"]),
    (
        letters("Java", "Jv", Tint::Blue),
        &["java", "gradle", "gradlew", "mvn", "mvnw", "kotlin", "sbt"],
    ),
    (letters("Swift", "Sw", Tint::Purple), &["swift", "swiftc", "xcodebuild"]),
    (letters("PHP", "Ph", Tint::Purple), &["php", "composer", "artisan"]),
    (letters("Elixir", "Ex", Tint::Purple), &["mix", "iex", "elixir"]),
    (letters(".NET", "Nt", Tint::Purple), &["dotnet"]),
    (letters("Zig", "Zg", Tint::Gray), &["zig"]),
    (
        symbol("Build", Symbol::Hammer, Tint::Gray),
        &["make", "gmake", "cmake", "ninja", "just", "bazel", "task"],
    ),
    (
        symbol("Database", Symbol::Database, Tint::Cyan),
        &[
            "psql",
            "pgcli",
            "mysql",
            "mycli",
            "mariadb",
            "sqlite3",
            "duckdb",
            "redis-cli",
            "mongosh",
            "clickhouse-client",
            "sqlplus",
        ],
    ),
    (symbol("Remote", Symbol::Globe, Tint::Blue), &["ssh", "mosh", "sftp"]),
    (
        symbol("Monitor", Symbol::Pulse, Tint::Green),
        &["htop", "top", "btop", "btm", "glances", "nvtop", "iotop"],
    ),
    (symbol("Git", Symbol::Branch, Tint::Purple), &["git", "lazygit", "tig", "gitui", "gh"]),
    (
        symbol("Docker", Symbol::Container, Tint::Blue),
        &["docker", "docker-compose", "podman", "lazydocker"],
    ),
    (symbol("Kubernetes", Symbol::Helm, Tint::Blue), &["kubectl", "k9s", "helm", "stern"]),
    (symbol("Terraform", Symbol::Stack, Tint::Purple), &["terraform", "tofu", "terragrunt"]),
    (
        symbol("Pager", Symbol::Page, Tint::Gray),
        &["less", "more", "man", "tail", "bat", "journalctl"],
    ),
    (symbol("Download", Symbol::Download, Tint::Cyan), &["curl", "wget", "rsync", "aria2c"]),
    (symbol("Multiplexer", Symbol::Columns, Tint::Gray), &["tmux", "screen", "zellij"]),
];

impl Program {
    /// The first program of a command line that is known, behind `sudo`,
    /// `env` and the like.
    pub fn of(command: &str) -> Option<Self> {
        line::commands(command).iter().find_map(|it| Self::tool(&it.tool, &it.arguments))
    }

    /// What the first program of a line is called, known or not.
    pub fn called(command: &str) -> Option<String> {
        line::commands(command).into_iter().next().map(|it| it.tool)
    }

    fn tool(tool: &str, arguments: &[String]) -> Option<Self> {
        if TEST_TOOLS.contains(&tool) {
            return Some(TESTS);
        }
        // `python3.12`, `pip3`.
        let numbered = tool.starts_with("python") || tool.starts_with("pip");
        let end = tool.find(|c: char| !c.is_alphabetic()).filter(|_| numbered);
        let base = &tool[..end.unwrap_or(tool.len())];
        let known = PROGRAMS.iter().find(|it| it.1.contains(&base))?.0;
        let tests = RUNNERS.contains(&base) && runs_tests(arguments);
        Some(if tests { TESTS } else { known })
    }

    /// Every program there is, for whoever has a picture for each.
    pub fn all() -> impl Iterator<Item = Self> {
        PROGRAMS.iter().map(|it| it.0).chain([TESTS])
    }
}

/// `npm test`, `npm run test:unit`, `python -m pytest`, `npx vitest`.
fn runs_tests(arguments: &[String]) -> bool {
    let mut words = arguments.iter().map(String::as_str).filter(|it| !it.starts_with(['-', '+']));
    let first = words.next();
    let verb = match first {
        Some("run" | "exec" | "x" | "dlx") => words.next(),
        first => first,
    };
    verb.is_some_and(|it| {
        matches!(it, "test" | "tests" | "nextest")
            || it.starts_with("test:")
            || TEST_TOOLS.contains(&it)
    })
}

/// What a pane is, whatever runs in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Agent,
    Server,
    Shell,
    Remote,
    Container,
    Pod,
    File,
}

impl Kind {
    /// `title`: what the shell last set, which with its integration is the
    /// running command. `listens`: something in the pane takes connections,
    /// which is what makes a shell a server.
    pub fn of(agent: Option<Agent>, title: &str, listens: bool) -> Self {
        match () {
            () if agent.is_some() => Self::Agent,
            () if is_container(title) => Self::Container,
            () if is_pod(title) => Self::Pod,
            () if is_remote(title) => Self::Remote,
            () if listens => Self::Server,
            () => Self::Shell,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Agent => "Agent",
            Self::Server => "Server",
            Self::Shell => "Shell",
            Self::Remote => "Remote",
            Self::Container => "Container",
            Self::Pod => "Pod",
            Self::File => "File",
        }
    }

    fn symbol(self) -> Symbol {
        match self {
            Self::Agent => Symbol::Spark,
            Self::Server => Symbol::Cube,
            Self::Shell => Symbol::Chevron,
            Self::Remote => Symbol::Globe,
            Self::Container => Symbol::Container,
            Self::Pod => Symbol::Pod,
            Self::File => Symbol::Page,
        }
    }
}

/// Words without the assignments before the command.
fn unassigned(title: &str, also: &[&str]) -> Vec<String> {
    let before =
        |it: &String| also.contains(&it.as_str()) || (it.contains('=') && !it.starts_with('-'));
    line::words(title).into_iter().skip_while(before).collect()
}

/// Past a tool's own options, those of `valued` with the word after them.
fn past_options<'a>(mut words: &'a [String], valued: &[&str]) -> &'a [String] {
    while let Some((first, rest)) = words.split_first().filter(|it| it.0.starts_with('-')) {
        let takes = valued.contains(&first.as_str()) && !rest.is_empty();
        words = if takes { &rest[1..] } else { rest };
    }
    words
}

/// A shell in a container: `docker exec`, `attach`, `debug`, an interactive
/// `run`, Compose's `exec` and `run`; Podman's too.
fn is_container(title: &str) -> bool {
    const COMPOSE_VALUED: &[&str] = &[
        "-p",
        "--project-name",
        "-f",
        "--file",
        "--profile",
        "--project-directory",
        "--env-file",
        "--ansi",
        "--progress",
        "--parallel",
    ];
    let words = unassigned(title, &["exec", "env"]);
    let Some((tool, mut rest)) = words.split_first() else { return false };
    if !matches!(tool.as_str(), "docker" | "podman") {
        return false;
    }
    let compose = rest.first().is_some_and(|it| it == "compose");
    if compose {
        rest = past_options(&rest[1..], COMPOSE_VALUED);
    } else if rest.first().is_some_and(|it| it == "container") {
        rest = &rest[1..];
    }
    let interactive = |it: &String| matches!(it.as_str(), "-it" | "-ti" | "-i" | "--interactive");
    match rest.first().map(String::as_str) {
        Some("exec" | "attach" | "debug") => true,
        Some("run") => compose || rest.iter().any(interactive),
        _ => false,
    }
}

/// A shell in a pod: `kubectl exec`, `attach` or `debug` with its input. One
/// without runs a command and ends.
fn is_pod(title: &str) -> bool {
    const VALUED: &[&str] = &[
        "--context",
        "-n",
        "--namespace",
        "--kubeconfig",
        "--cluster",
        "--user",
        "-s",
        "--server",
        "--as",
        "--as-group",
        "--token",
        "--request-timeout",
        "--cache-dir",
        "-v",
    ];
    let words = unassigned(title, &[]);
    let Some((tool, rest)) = words.split_first() else { return false };
    if tool.rsplit('/').next() != Some("kubectl") {
        return false;
    }
    let Some((verb, options)) = past_options(rest, VALUED).split_first() else { return false };
    let takes_input = |it: &String| match it.as_str() {
        "--stdin" | "--stdin=true" | "-i=true" => true,
        // Short ones together: -it, -ti, -i, -itq.
        it => it.strip_prefix('-').is_some_and(|it| {
            it.contains('i') && it.chars().all(|it| matches!(it, 'i' | 't' | 'q'))
        }),
    };
    matches!(verb.as_str(), "exec" | "attach" | "debug")
        && options.iter().take_while(|it| *it != "--").any(takes_input)
}

/// `ssh host`, `mosh host`, or the prompt a remote shell set: `user@host`
/// before any space, which is what ssh leaves in the title.
fn is_remote(title: &str) -> bool {
    let Some(first) = title.split_whitespace().next() else { return false };
    if matches!(first, "ssh" | "mosh") {
        return true;
    }
    let named = |it: (&str, &str)| !it.0.is_empty() && !it.1.is_empty();
    first.split_once('@').is_some_and(named) && !first.contains('/')
}

/// One tile of a tab's icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tile {
    pub name: &'static str,
    pub glyph: Glyph,
    /// A program's own; None for the strip's text colour.
    pub tint: Option<Tint>,
}

impl From<Agent> for Tile {
    fn from(it: Agent) -> Self {
        Self { name: it.name(), glyph: Glyph::Symbol(it.symbol()), tint: None }
    }
}

impl From<Program> for Tile {
    fn from(it: Program) -> Self {
        Self { name: it.name, glyph: it.glyph, tint: Some(it.tint) }
    }
}

impl From<Kind> for Tile {
    fn from(it: Kind) -> Self {
        Self { name: it.name(), glyph: Glyph::Symbol(it.symbol()), tint: None }
    }
}

impl Tile {
    /// One pane's; None for a shell at its prompt. A program gives way to
    /// where the pane is, and names a server by what serves.
    pub fn of(agent: Option<Agent>, program: Option<Program>, kind: Kind) -> Option<Self> {
        if let Some(agent) = agent {
            return Some(agent.into());
        }
        match kind {
            Kind::Container | Kind::Pod | Kind::Remote | Kind::File => Some(kind.into()),
            Kind::Server => Some(program.map_or(kind.into(), Self::from)),
            Kind::Agent | Kind::Shell => program.map(Self::from),
        }
    }

    /// A tab's, from its panes', the one with the keyboard first: each once,
    /// two at most, and a plain shell only when there is nothing else.
    pub fn stack(panes: impl IntoIterator<Item = Option<Self>>) -> Vec<Self> {
        let mut tiles: Vec<Self> = Vec::new();
        for tile in panes.into_iter().flatten() {
            if tiles.len() < 2 && tiles.iter().all(|it| it.name != tile.name) {
                tiles.push(tile);
            }
        }
        if tiles.is_empty() {
            tiles.push(Kind::Shell.into());
        }
        tiles
    }
}
