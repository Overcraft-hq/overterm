//! What an agent is held off from as long as the person hasn't allowed it: each guard
//! for one kind of command, in the form that every agent takes ([`Denials`]).
//!
//! [`terraform`]'s goes beside these: it isn't a matter of the pane but of the checkout.

mod terraform;

use overterm_activity::agent::Agent;

pub use self::terraform::terraform;
use crate::denials::{Denials, Guard, Refused};

/// One switch in Settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    /// `pkill node` for a port of its own ends the servers of every worktree.
    MassKill,
    /// `kubectl` and `helm`, where they reach a cluster that the person has marked as
    /// production.
    ProductionCluster,
    ForcePush,
    MergePullRequest,
    DockerPrune,
}

impl Kind {
    pub const ALL: [Self; 5] = [
        Self::MassKill,
        Self::ProductionCluster,
        Self::ForcePush,
        Self::MergePullRequest,
        Self::DockerPrune,
    ];

    pub fn setting(self) -> &'static str {
        match self {
            Self::MassKill => "agents.killGuard",
            Self::ProductionCluster => "agents.denyProductionClusterWrites",
            Self::ForcePush => "agents.denyForcePush",
            Self::MergePullRequest => "agents.denyPullRequestMerge",
            Self::DockerPrune => "agents.denyDockerPrune",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::MassKill => "Killing processes by name, by group or all at once",
            Self::ProductionCluster => "kubectl and helm writes on a production cluster",
            Self::ForcePush => "git force-push",
            Self::MergePullRequest => "Merging pull requests",
            Self::DockerPrune => "docker system, volume and image prune",
        }
    }

    fn guard(self) -> Guard {
        let (name, what, rules) = match self {
            Self::MassKill => ("kill", "pkill, killall and kill of a group", mass_kill()),
            Self::ProductionCluster => {
                ("cluster", "kubectl and helm writes on production", cluster())
            }
            Self::ForcePush => ("push", "git force-push", force_push()),
            Self::MergePullRequest => ("merge", "gh pr merge", merge()),
            Self::DockerPrune => ("prune", "docker prune", prune()),
        };
        let Rules { claude, opencode, gemini } = rules;
        let claude = claude.into_iter().map(|it| format!("Bash({it})")).collect();
        Guard { name, what: what.into(), claude, opencode, gemini }
    }
}

/// The denials of those that are `on`. `reaches_production`: a plain `kubectl` in the
/// pane would talk to a cluster that is marked so.
pub fn denials(on: &[Kind], reaches_production: bool) -> Denials {
    let applies = |it: &&Kind| **it != Kind::ProductionCluster || reaches_production;
    Kind::ALL.iter().filter(|it| on.contains(it)).filter(applies).map(|it| it.guard()).collect()
}

/// How far an agent keeps to such rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keeps {
    /// Read in its own source.
    Rules,
    /// By its documentation: nobody has seen it.
    RulesItSays,
    /// It takes none for one start.
    None,
}

pub fn keeps(agent: Agent, has_policies: bool) -> Keeps {
    match agent {
        Agent::Claude => Keeps::RulesItSays,
        Agent::Opencode => Keeps::Rules,
        Agent::Gemini if !has_policies => Keeps::Rules,
        Agent::Gemini | Agent::Codex | Agent::Pi => Keeps::None,
    }
}

struct Rules {
    /// `X:*` is a beginning that ends at a word, `*` anything. Claude Code tries each
    /// command of a chain, without `sudo` and the like before it.
    claude: Vec<String>,
    /// The whole of each command of a chain, with all that is before it.
    opencode: Vec<String>,
    /// From the first letter of the whole line on.
    gemini: Vec<Refused>,
}

/// Up to a later command of a chain, or none; inside the command's own string.
const CHAINED: &str = r#"([^"]*[;&|] *)?"#;
/// Words of one command.
const WORDS: &str = r#"[^";&|]*"#;
/// A word's end.
const END: &str = r#"( |"|$)"#;

fn all(rules: &[&str]) -> Vec<String> {
    rules.iter().map(|it| (*it).to_owned()).collect()
}

fn chained(rules: &[String]) -> Vec<Refused> {
    rules.iter().map(|it| Refused::Expression(format!("{CHAINED}{it}"))).collect()
}

fn mass_kill() -> Rules {
    let mut gemini = vec![Refused::Beginning(all(&[
        "pkill",
        "killall",
        "sudo pkill",
        "sudo killall",
        "xargs kill",
    ]))];
    gemini.extend(chained(&[
        format!("(sudo )?(pkill|killall){END}"),
        format!("kill -{WORDS} -"),
        "kill -- -".into(),
        format!(r#"kill( -[^";&| ]+)* 0{END}"#),
        format!("kill {WORDS}[$][(]"),
        format!("kill {WORDS}`"),
    ]));
    gemini.push(Refused::Expression(format!(r#"[^"]*xargs( {WORDS})? kill{END}"#)));
    Rules {
        claude: all(&[
            "pkill:*",
            "killall:*",
            // A group, or all that the person runs.
            "kill -* -*",
            "kill -- -*",
            "kill 0",
            "kill * 0",
            // Whatever a command or a pipe has found.
            "kill *$(*",
            "kill *`*",
            "xargs kill:*",
            "xargs * kill",
            "xargs * kill *",
        ]),
        opencode: all(&[
            "pkill*",
            "killall*",
            "sudo pkill*",
            "sudo killall*",
            "kill -* -*",
            "kill -- -*",
            "kill 0",
            "kill * 0",
            "kill *$(*",
            "kill *`*",
            "xargs kill*",
            "xargs * kill",
            "xargs * kill *",
        ]),
        gemini,
    }
}

fn cluster() -> Rules {
    /// What changes a cluster, or reaches into a pod.
    const KUBECTL: [&str; 27] = [
        "apply",
        "create",
        "delete",
        "edit",
        "patch",
        "replace",
        "scale",
        "autoscale",
        "label",
        "annotate",
        "taint",
        "drain",
        "cordon",
        "uncordon",
        "expose",
        "run",
        "set",
        "cp",
        "exec",
        "debug",
        "attach",
        "rollout restart",
        "rollout undo",
        "rollout pause",
        "rollout resume",
        "certificate approve",
        "certificate deny",
    ];
    const HELM: [&str; 8] =
        ["install", "upgrade", "uninstall", "delete", "del", "un", "rollback", "test"];
    let of = |tool: &str, writes: &[&str]| {
        // The word itself, or after flags: so `kubectl auth can-i create pods` stays.
        let claude =
            writes.iter().flat_map(|it| [format!("{tool} {it}:*"), format!("{tool} -* {it} *")]);
        let opencode = writes.iter().flat_map(|it| {
            [format!("{tool} {it}"), format!("{tool} {it} *"), format!("{tool} -* {it} *")]
        });
        let either = writes.join("|").replace(' ', " +");
        (
            claude.collect::<Vec<_>>(),
            opencode.collect::<Vec<_>>(),
            format!("(sudo )?{tool}( -{WORDS})? ({either}){END}"),
        )
    };
    let (kubectl, helm) = (of("kubectl", &KUBECTL), of("helm", &HELM));
    Rules {
        claude: [kubectl.0, helm.0].concat(),
        opencode: [kubectl.1, helm.1].concat(),
        gemini: chained(&[kubectl.2, helm.2]),
    }
}

fn force_push() -> Rules {
    let rules = ["", " *"].iter().flat_map(|global| {
        ["--force*", "* --force*", "-f*", "* -f*", "* +*"]
            .map(|it| format!("git{global} push {it}"))
    });
    let rules: Vec<String> = rules.collect();
    let gemini = format!("git( {WORDS})? push( {WORDS})? (--force|-f{END}|[+])");
    Rules { claude: rules.clone(), opencode: rules, gemini: chained(&[gemini]) }
}

fn merge() -> Rules {
    let calls = ["gh api *pulls/*/merge*", "gh api graphql *mergePullRequest*"];
    Rules {
        claude: [&all(&["gh pr merge:*", "gh pr * merge *"])[..], &all(&calls)].concat(),
        opencode: [
            &all(&["gh pr merge", "gh pr merge *", "gh pr * merge", "gh pr * merge *"])[..],
            &all(&calls),
        ]
        .concat(),
        gemini: chained(&[
            format!("gh pr( {WORDS})? merge{END}"),
            format!("gh api {WORDS}pulls/{WORDS}/merge"),
            format!("gh api graphql {WORDS}mergePullRequest"),
        ]),
    }
}

fn prune() -> Rules {
    const OF: [&str; 3] = ["system", "volume", "image"];
    let claude =
        OF.iter().flat_map(|it| [format!("docker {it} prune:*"), format!("docker * {it} prune*")]);
    let opencode = OF.iter().flat_map(|it| {
        ["docker ", "docker * ", "sudo docker "].map(|before| format!("{before}{it} prune*"))
    });
    let gemini = format!("(sudo )?docker( {WORDS})? ({}) prune{END}", OF.join("|"));
    Rules { claude: claude.collect(), opencode: opencode.collect(), gemini: chained(&[gemini]) }
}
