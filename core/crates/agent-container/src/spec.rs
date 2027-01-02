//! What an agent's container is made with, and what it is never made with.
//!
//! Each mount is at the path that it has here, so that a path which the agent says is
//! one that the person can open, and git finds the worktree's own folder where its file
//! says it is. Of the repository's git folder only what a commit writes is writable: the
//! objects, the refs, their logs and this worktree's own folder. All else there says what
//! git runs on this computer, or where it reads that — `config`, `hooks`, a `commondir`
//! that leads elsewhere — and an agent that could write it would have its commands run
//! here, by the person's next `git status`.

use std::collections::BTreeMap;

use overterm_agents::isolation::{System, credentials};
use overterm_docker::commands::quote;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::network::Network;
use crate::{Checkout, Error, NAME};

/// The image's `agent`. Never root, and nothing in the image makes it that.
pub const USER: &str = "1000:1000";
pub const HOME: &str = "/home/agent";
/// Where the folder of its panes' files for Claude Code is.
pub const TOOLS: &str = "/home/agent/.overterm/mcp";
pub const CLAUDE_HOME: &str = "/home/agent/.claude";
pub const CODEX_HOME: &str = "/home/agent/.codex";
/// What the container itself runs: nothing. An agent comes by `docker exec`.
pub const COMMAND: [&str; 2] = ["sleep", "infinity"];

/// What is written on each, by which it is found again. The sweep goes by [`OWNER`]
/// beside [`LABEL`], and takes nothing that hasn't both.
pub const LABEL: &str = "overterm-preview.agent-container";
pub const OWNER: &str = "overterm-preview.owner";
pub const WORKTREE: &str = "overterm-preview.worktree";
pub const REPOSITORY: &str = "overterm-preview.repository";
pub const TASK: &str = "overterm-preview.task";
pub const LOGIN: &str = "overterm-preview.agent-login";

/// The variables that one is made with: these, and no other ever. None is a key.
pub const VARIABLES: [&str; 16] = [
    "HOME",
    "TERM",
    "TERM_PROGRAM",
    "COLORTERM",
    "CLAUDE_CONFIG_DIR",
    "CODEX_HOME",
    "GIT_AUTHOR_NAME",
    "GIT_AUTHOR_EMAIL",
    "GIT_COMMITTER_NAME",
    "GIT_COMMITTER_EMAIL",
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "http_proxy",
    "https_proxy",
    "NO_PROXY",
    "no_proxy",
];

/// Below the home folder and never in a container, beside the person's keys
/// ([`credentials`]): what the agents and Docker keep of his.
const NEVER: [&str; 7] =
    [".docker", ".gnupg", ".claude", ".claude.json", ".codex", ".gemini", ".local/share/opencode"];
/// Where a system keeps its sockets.
const SOCKETS: [&str; 4] = ["/var/run", "/private/var/run", "/run", "/private/run"];

/// Who the agent commits as: the person, as his git here says it. In the container git
/// can't write a config.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    pub name: String,
    pub email: String,
}

/// What one may take of Docker's machine, so that no agent takes all of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub memory: i64,
    pub cpus: i64,
    pub processes: i64,
}

impl Limits {
    /// Half of the machine's, 4 GiB and 4 processors at most; 2 of each where the engine
    /// doesn't say what it has.
    pub fn of(cpus: Option<i64>, memory: Option<i64>) -> Self {
        let memory = memory.map_or(2 << 30, |it| (it / 2).clamp(1 << 30, 4 << 30));
        let cpus = cpus.map_or(2, |it| (it / 2).clamp(1, 4));
        Self { memory, cpus, processes: 2048 }
    }
}

/// One folder or file of this computer's in the container.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mount {
    pub source: String,
    pub target: String,
    pub is_read_only: bool,
}

/// What a container is made of.
#[derive(Debug, Clone)]
pub struct Spec {
    pub name: String,
    pub image: String,
    pub checkout: Checkout,
    /// The task's branch.
    pub task: String,
    pub identity: Option<Identity>,
    /// The folder of its panes' files, its own alone.
    pub tools: String,
    pub limits: Limits,
    /// The task's own ports, on this computer's loopback by the same numbers.
    pub ports: Vec<u16>,
    pub network: Network,
    /// Whose it is: [`crate::store::owner`].
    pub owner: String,
    /// The person's home folder: nothing of it goes in but the worktree and its
    /// repository.
    pub home: String,
}

impl Spec {
    pub fn mounts(&self) -> Vec<Mount> {
        let Checkout { worktree, own, shared, writable } = &self.checkout;
        let here =
            |path: String, is_read_only| Mount { source: path.clone(), target: path, is_read_only };
        // Each before what lies over a part of it.
        let mut mounts = vec![here(worktree.clone(), false), here(shared.clone(), true)];
        mounts.extend(writable.iter().map(|it| here(format!("{shared}/{it}"), false)));
        mounts.push(here(own.clone(), false));
        // What says where git's folder and its config are.
        let said = ["commondir", "gitdir", "config.worktree"];
        mounts.extend(said.iter().map(|it| here(format!("{own}/{it}"), true)));
        mounts.push(here(format!("{worktree}/.git"), true));
        let (source, target) = (self.tools.clone(), TOOLS.to_owned());
        mounts.push(Mount { source, target, is_read_only: true });
        mounts
    }

    /// Where the agents' own folders are kept: by repository, so that the person signs in
    /// once for all its tasks, and an agent never reads what another project's was told.
    pub fn logins(&self) -> [(String, &'static str); 2] {
        let repository = self.checkout.repository();
        [
            (login(&format!("{NAME}-claude-"), repository), CLAUDE_HOME),
            (login(&format!("{NAME}-codex-"), repository), CODEX_HOME),
        ]
    }

    pub fn environment(&self) -> Vec<String> {
        let mut environment: Vec<String> = [
            ("HOME", HOME),
            ("TERM", "xterm-256color"),
            // By this an agent knows a terminal that shows its notices.
            ("TERM_PROGRAM", "ghostty"),
            ("COLORTERM", "truecolor"),
            ("CLAUDE_CONFIG_DIR", CLAUDE_HOME),
            ("CODEX_HOME", CODEX_HOME),
        ]
        .iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
        if let Some(Identity { name, email }) = &self.identity {
            for role in ["AUTHOR", "COMMITTER"] {
                environment.push(format!("GIT_{role}_NAME={name}"));
                environment.push(format!("GIT_{role}_EMAIL={email}"));
            }
        }
        environment.extend(self.network.environment());
        environment
    }

    pub fn labels(&self) -> BTreeMap<&'static str, String> {
        BTreeMap::from([
            (LABEL, "1".to_owned()),
            (OWNER, self.owner.clone()),
            (WORKTREE, self.checkout.worktree.clone()),
            (REPOSITORY, self.checkout.repository().to_owned()),
            (TASK, self.task.clone()),
        ])
    }

    /// Docker's network for it: its own, or the one that every container is on.
    pub fn docker_network(&self) -> String {
        if self.network.is_held() { network_of(&self.name) } else { "bridge".to_owned() }
    }

    /// Why none may be made of this. Looked at before each is.
    pub fn refusal(&self) -> Option<String> {
        let Checkout { worktree, own, shared, .. } = &self.checkout;
        if !is_name(&self.name) {
            return Some(format!("“{}” is no name for a container.", self.name));
        }
        if self.image.is_empty() || self.image.starts_with('-') {
            return Some("It has no image.".into());
        }
        if self.ports.contains(&0) {
            return Some("0 is no port.".into());
        }
        let mounts = self.mounts();
        for path in mounts.iter().map(|it| &it.source).chain([&self.home]) {
            if !is_plain(path) {
                return Some(format!("“{path}” is no plain path."));
            }
        }
        // In the main worktree the git folder is the agent's to move away: it could lay
        // another in its place, with a config of its own.
        if own == shared || inside(shared, worktree) || inside(worktree, shared) {
            return Some(
                "An agent’s container is for a worktree beside the repository, not for the \
                 repository’s own folder."
                    .into(),
            );
        }
        if !inside(own, shared) {
            return Some("The worktree’s git folder isn’t in its repository’s.".into());
        }
        let (home, never) = (&self.home, never(&self.home));
        for source in mounts.iter().map(|it| &it.source) {
            if inside(home, source) {
                return Some(format!("It would be given {source}, with the home folder in it."));
            }
            if let Some(kept) = never.iter().find(|it| inside(source, it) || inside(it, source)) {
                return Some(format!("It would be given {source}, and {kept} is never given."));
            }
            let is_socket = SOCKETS.iter().any(|it| inside(source, it));
            if is_socket || source.to_lowercase().contains("docker.sock") {
                return Some(format!("It would be given {source}: never a socket."));
            }
        }
        let environment = self.environment();
        let is_known = |it: &&String| {
            let name = it.split('=').next().unwrap_or_default();
            VARIABLES.contains(&name) && !it.contains(char::is_control)
        };
        let other = environment.iter().find(|it| !is_known(it))?;
        let name = other.split('=').next().unwrap_or_default();
        Some(format!("It would be given {name} as it is never given."))
    }

    /// What the engine is asked to make: the body of `POST /containers/create`.
    pub fn body(&self) -> Result<Value, Error> {
        if let Some(why) = self.refusal() {
            return Err(Error(why));
        }
        // Behind the egress these would open nothing: it has them.
        let ports = if self.network.is_held() { &[][..] } else { &self.ports };
        let (exposed, bound) = published(ports);
        // By `Mounts` and not by `Binds`, which make a folder of what isn't there.
        let mut mounts: Vec<Value> = self
            .mounts()
            .iter()
            .map(|it| {
                json!({"Type": "bind", "Source": it.source, "Target": it.target, "ReadOnly": it.is_read_only})
            })
            .collect();
        for (volume, target) in self.logins() {
            let labels = json!({LOGIN: "1", REPOSITORY: self.checkout.repository()});
            mounts.push(json!({
                "Type": "volume", "Source": volume, "Target": target, "ReadOnly": false,
                "VolumeOptions": {"Labels": labels},
            }));
        }
        Ok(json!({
            "Image": self.image,
            "Cmd": COMMAND,
            "User": USER,
            "WorkingDir": self.checkout.worktree,
            "Env": self.environment(),
            "Labels": self.labels(),
            "ExposedPorts": exposed,
            "Tty": false,
            "HostConfig": {
                "Init": true,
                "Mounts": mounts,
                "Memory": self.limits.memory,
                "MemorySwap": self.limits.memory,
                "NanoCpus": self.limits.cpus * 1_000_000_000,
                "PidsLimit": self.limits.processes,
                "CapDrop": ["ALL"],
                "SecurityOpt": ["no-new-privileges"],
                "PortBindings": bound,
                "NetworkMode": self.docker_network(),
                "RestartPolicy": {"Name": "no"},
            },
        }))
    }
}

/// Each port by its own number on this computer's loopback alone: what is exposed, and
/// where it is bound.
pub(crate) fn published(ports: &[u16]) -> (Value, Value) {
    let (mut exposed, mut bound) = (Map::new(), Map::new());
    for port in ports {
        let key = format!("{port}/tcp");
        exposed.insert(key.clone(), json!({}));
        bound.insert(key, json!([{"HostIp": "127.0.0.1", "HostPort": port.to_string()}]));
    }
    (exposed.into(), bound.into())
}

/// What of the home folder is in no container.
fn never(home: &str) -> Vec<String> {
    let home = home.trim_end_matches('/');
    // As on a Mac: nowhere else is one made.
    let mut all = credentials(System::Mac, home);
    all.extend(NEVER.iter().map(|it| format!("{home}/{it}")));
    all
}

/// The container's own network, where it has one.
pub fn network_of(name: &str) -> String {
    format!("{name}-net")
}

/// The name of a new one: the repository's and the branch's, and a number where there is
/// one of that name.
pub fn name(repository: &str, branch: &str, is_taken: impl Fn(&str) -> bool) -> String {
    const LONGEST: usize = 60;
    let whole = format!("{NAME}-{}-{}", slug(file_name(repository)), slug(branch));
    let base = cut(&whole, LONGEST);
    if !is_taken(&base) {
        return base;
    }
    let numbered = (2_u32..).map(|number| {
        let end = format!("-{number}");
        format!("{}{end}", cut(&base, LONGEST - end.len()))
    });
    numbered.into_iter().find(|it| !is_taken(it)).unwrap_or(base)
}

fn login(beginning: &str, repository: &str) -> String {
    let digest = Sha256::digest(repository.as_bytes());
    let digest: String = digest.iter().take(4).map(|it| format!("{it:02x}")).collect();
    format!("{}-{digest}", cut(&format!("{beginning}{}", slug(file_name(repository))), 50))
}

fn file_name(path: &str) -> &str {
    path.trim_end_matches('/').rsplit('/').next().unwrap_or_default()
}

/// At most so many letters, with no dash at the end. All are ASCII.
fn cut(text: &str, longest: usize) -> String {
    text.get(..longest).unwrap_or(text).trim_end_matches('-').to_owned()
}

/// Small letters, digits and single dashes; `x` where nothing is left.
fn slug(text: &str) -> String {
    let mut slug = String::new();
    for letter in text.to_lowercase().chars() {
        if letter.is_ascii_alphanumeric() {
            slug.push(letter);
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug = slug.trim_end_matches('-');
    if slug.is_empty() { "x".to_owned() } else { slug.to_owned() }
}

/// Docker's rule for a name.
pub fn is_name(name: &str) -> bool {
    let mut letters = name.chars();
    name.len() > 1
        && letters.next().is_some_and(|it| it.is_ascii_alphanumeric())
        && letters.all(|it| it.is_ascii_alphanumeric() || "_.-".contains(it))
}

/// From the root, and no way around in it.
pub(crate) fn is_plain(path: &str) -> bool {
    path.len() > 1
        && path.starts_with('/')
        && !path.contains(char::is_control)
        && path[1..].split('/').all(|it| !matches!(it, "" | "." | ".."))
}

/// Whether `path` is `folder` or below it, by whole names. Two that differ in the size of
/// their letters are one folder on most Macs.
pub(crate) fn inside(path: &str, folder: &str) -> bool {
    let (path, folder) = (path.to_lowercase(), folder.to_lowercase());
    let folder = folder.trim_end_matches('/');
    path.strip_prefix(folder).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// The same as `docker run` would have it, for the person to read and to try by hand.
impl std::fmt::Display for Spec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut words: Vec<String> = ["docker", "run", "-d", "--name", &self.name, "--init"]
            .iter()
            .map(|it| (*it).to_owned())
            .collect();
        let mut add = |flag: &str, value: String| words.extend([flag.to_owned(), value]);
        add("--user", USER.into());
        add("--cap-drop", "ALL".into());
        add("--security-opt", "no-new-privileges".into());
        add("--memory", self.limits.memory.to_string());
        add("--memory-swap", self.limits.memory.to_string());
        add("--cpus", self.limits.cpus.to_string());
        add("--pids-limit", self.limits.processes.to_string());
        if self.network.is_held() {
            add("--network", self.docker_network());
        }
        add("-w", self.checkout.worktree.clone());
        for it in self.mounts() {
            let (source, target) = (field("source", &it.source), field("target", &it.target));
            let end = if it.is_read_only { ",readonly" } else { "" };
            add("--mount", format!("type=bind,{source},{target}{end}"));
        }
        for (volume, target) in self.logins() {
            add("--mount", format!("type=volume,source={volume},target={target}"));
        }
        for port in self.ports.iter().filter(|_| !self.network.is_held()) {
            add("-p", format!("127.0.0.1:{port}:{port}"));
        }
        for variable in self.environment() {
            add("-e", variable);
        }
        for (name, value) in self.labels() {
            add("--label", format!("{name}={value}"));
        }
        words.push(self.image.clone());
        words.extend(COMMAND.map(str::to_owned));
        let quoted: Vec<String> = words.iter().map(|it| quote(it)).collect();
        f.write_str(&quoted.join(" "))
    }
}

/// `--mount` reads a line of CSV.
fn field(name: &str, value: &str) -> String {
    let text = format!("{name}={value}");
    if text.contains([',', '"']) { format!("\"{}\"", text.replace('"', "\"\"")) } else { text }
}

#[cfg(test)]
mod tests;
