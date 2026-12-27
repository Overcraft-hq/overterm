//! What each agent is refused, asked of its rules as it reads them itself. These are
//! models of the agents' matchers and not their own code.

use overterm_agents::card::Agent;
use overterm_agents::guards::{Keeps, Kind, denials, keeps};
use overterm_agents::start::{Start, Started};
use overterm_command_line as line;
use regex::Regex;
use serde_json::{Value, json};

fn started(agent: Agent, on: &[Kind]) -> Started {
    let denials = denials(on, true);
    Start { denials, folder: "/support", ..Start::default() }.of(agent).unwrap()
}

/// `*` for anything, over the whole command.
fn fits(pattern: &str, command: &str) -> bool {
    let pattern = regex::escape(pattern).replace(r"\*", ".*");
    Regex::new(&format!("(?s)^{pattern}$")).unwrap().is_match(command)
}

/// Each command of a chain, as it is written.
fn parts(command: &str) -> Vec<String> {
    let mut parts = vec![String::new()];
    let mut quote = None;
    for letter in command.chars() {
        match (quote, letter) {
            (Some(open), _) if open == letter => quote = None,
            (None, '\'' | '"') => quote = Some(letter),
            (None, '|' | ';' | '&') => {
                parts.push(String::new());
                continue;
            }
            _ => {}
        }
        parts.last_mut().unwrap().push(letter);
    }
    parts.into_iter().map(|it| it.trim().to_owned()).filter(|it| !it.is_empty()).collect()
}

/// Claude Code tries the line, each command in it, and each without what is before the
/// program: `sudo`, a variable, a folder.
fn claude_refuses(rules: &str, command: &str) -> bool {
    let mut tried = parts(command);
    let bare = line::commands(command).into_iter();
    tried.extend(bare.map(|it| [vec![it.tool], it.arguments].concat().join(" ")));
    tried.push(command.to_owned());
    rules.strip_prefix("Bash(").and_then(|it| it.strip_suffix(')')).unwrap().split("),Bash(").any(
        |rule| {
            tried.iter().any(|command| match rule.strip_suffix(":*") {
                Some(start) => command == start || command.starts_with(&format!("{start} ")),
                None => fits(rule, command),
            })
        },
    )
}

fn opencode_refuses(rules: &str, command: &str) -> bool {
    let rules: Value = serde_json::from_str(rules).unwrap();
    let rules = rules["bash"].as_object().unwrap();
    parts(command)
        .iter()
        .any(|command| rules.iter().any(|(rule, does)| does == "deny" && fits(rule, command)))
}

fn gemini_refuses(policy: &str, command: &str) -> bool {
    let call = json!({"command": command}).to_string();
    let policy: toml::Table = toml::from_str(policy).unwrap();
    policy["rule"].as_array().unwrap().iter().any(|rule| {
        assert_eq!(rule["toolName"].as_str(), Some("run_shell_command"));
        assert_eq!(rule["decision"].as_str(), Some("deny"));
        let start = r#""command":""#;
        let expressions: Vec<String> = match (rule.get("commandPrefix"), rule.get("commandRegex")) {
            (Some(all), None) => {
                let all = all.as_array().unwrap().iter().map(|it| it.as_str().unwrap());
                all.map(|it| format!(r#"{start}{}(?:[\s"]|\\")"#, regex::escape(it))).collect()
            }
            (None, Some(one)) => vec![format!("{start}{}", one.as_str().unwrap())],
            _ => panic!("{rule}"),
        };
        expressions.iter().any(|it| Regex::new(it).unwrap().is_match(&call))
    })
}

/// Which of the three refuse `command`.
fn refused(kind: Kind, command: &str) -> [bool; 3] {
    let claude = started(Agent::Claude, &[kind]);
    let opencode = started(Agent::Opencode, &[kind]);
    let gemini = started(Agent::Gemini, &[kind]);
    let policy = gemini.files.iter().find(|it| it.path.ends_with(".toml")).unwrap();
    [
        claude_refuses(claude.words.last().unwrap(), command),
        opencode_refuses(&opencode.variables[0].1, command),
        gemini_refuses(&policy.text, command),
    ]
}

#[test]
fn what_each_guard_refuses_and_what_it_lets_be() {
    use Kind::{DockerPrune, ForcePush, MassKill, MergePullRequest, ProductionCluster};
    for (kind, refuses, lets) in [
        (
            MassKill,
            vec![
                "pkill node",
                "pkill -f 'vite --port 5173'",
                "killall -9 Python",
                "sudo pkill -f vite",
                "kill -9 -1",
                "kill -TERM -4242",
                "kill -- -4242",
                "kill 0",
                "kill -9 0",
                "kill -9 $(lsof -ti :3000)",
                "kill `pgrep node`",
                "lsof -ti :3000 | xargs kill",
                "lsof -ti :3000 | xargs kill -9",
                "pgrep node | xargs -r kill",
                "cd app && pkill node",
                "npm test; killall node",
            ],
            vec![
                "kill 4242",
                "kill -9 4242",
                "kill -TERM 4242 4243",
                "kill -s KILL 4242",
                "kill %1",
                "kill 1024",
                "ps aux | grep node",
                "pgrep -f vite",
                "echo skill",
                "grep -rn killall docs",
                "npm run kill-port-docs",
            ],
        ),
        (
            ProductionCluster,
            vec![
                "kubectl apply -f x.yaml",
                "kubectl -n prod delete pod web-1",
                "kubectl --context=prod rollout restart deploy/api",
                "kubectl exec -it web-1 -- sh",
                "helm upgrade api ./chart",
                "helm -n prod rollback api 3",
                "cd deploy && kubectl scale deploy/api --replicas=0",
            ],
            vec![
                "kubectl get pods",
                "kubectl -n prod get pods",
                "kubectl auth can-i create pods",
                "kubectl logs web-1",
                "kubectl rollout status deploy/api",
                "helm list",
                "helm template ./chart",
            ],
        ),
        (
            ForcePush,
            vec![
                "git push --force",
                "git push -f origin main",
                "git push origin main --force-with-lease",
                "git push origin main -f",
                "git push origin +main",
                "git -C ../shop push --force",
                "git commit -am x && git push -f",
            ],
            vec![
                "git push",
                "git push origin feat/force",
                "git push -u origin main",
                "git fetch --force",
            ],
        ),
        (
            MergePullRequest,
            vec![
                "gh pr merge 12 --squash",
                "gh pr -R acme/shop merge 12",
                "gh api -X PUT repos/acme/shop/pulls/12/merge",
                "gh api graphql -f query='mutation { mergePullRequest(input: {}) }'",
            ],
            vec![
                "gh pr view 12",
                "gh pr checks 12",
                "gh api repos/acme/shop/pulls/12",
                "git merge main",
            ],
        ),
        (
            DockerPrune,
            vec![
                "docker system prune -af",
                "docker volume prune",
                "docker image prune -a",
                "docker --context prod system prune",
                "sudo docker system prune",
            ],
            vec!["docker ps", "docker image ls", "docker compose down", "docker container prune"],
        ),
    ] {
        for (commands, expected) in [(refuses, true), (lets, false)] {
            for command in commands {
                assert_eq!(refused(kind, command), [expected; 3], "{kind:?}: {command}");
            }
        }
    }
}

/// Claude Code takes off what is before a program, and the others have to be told.
#[test]
fn what_claude_code_sees_through() {
    for command in ["/usr/bin/pkill node", "FOO=1 pkill node", "timeout 5 pkill node"] {
        assert!(refused(Kind::MassKill, command)[0], "{command}");
    }
}

#[test]
fn a_cluster_is_guarded_where_it_is_production() {
    let what = |on: &[Kind], reaches| denials(on, reaches).what();
    let kinds = [Kind::DockerPrune, Kind::ProductionCluster, Kind::ForcePush];
    let all = "kubectl and helm writes on production, git force-push and docker prune";
    assert_eq!(what(&kinds, true), all);
    assert_eq!(what(&kinds, false), "git force-push and docker prune");
    assert_eq!(what(&[], true), "");
    let settings: std::collections::BTreeSet<_> = Kind::ALL.map(Kind::setting).into();
    assert_eq!(settings.len(), Kind::ALL.len());
}

#[test]
fn all_of_them_go_into_one_word_or_one_file() {
    let claude = started(Agent::Claude, &Kind::ALL);
    assert_eq!(claude.words.len(), 2);
    for rule in claude.words[1].strip_suffix(')').unwrap().split("),") {
        // It parts its rules at a comma.
        assert!(rule.starts_with("Bash(") && !rule.contains(','), "{rule}");
    }
    let gemini = started(Agent::Gemini, &Kind::ALL);
    let policy = gemini.files.last().unwrap();
    assert!(policy.path.ends_with("gemini-kill-cluster-push-merge-prune-deny.toml"));
    for agent in Agent::ALL {
        let unguarded = started(agent, &Kind::ALL).unguarded;
        assert_eq!(unguarded.is_some(), keeps(agent, false) == Keeps::None, "{agent:?}");
        let says_all = unguarded.is_none_or(|it| it.contains("gh pr merge and docker prune"));
        assert!(says_all);
    }
    assert_eq!(keeps(Agent::Gemini, true), Keeps::None);
}
