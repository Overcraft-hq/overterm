//! The words that each agent is started with, one by one.

use overterm_agents::card::Agent;
use overterm_agents::denials::{Denials, Guard, Refused};
use overterm_agents::start::*;
use serde_json::{Value, json};

const CLAUDE: &str = "0198f0a2-7c1e-7d10-9b4e-2f1c3d4e5f60";
const FOLDER: &str = "/support/agents";
const TOOLS: Tools =
    Tools { address: "http://127.0.0.1:4100/mcp/pane-1", config: "/support/mcp/pane-1.json" };

fn words(started: &Started) -> Vec<&str> {
    [started.program].into_iter().chain(started.words.iter().map(String::as_str)).collect()
}

fn of(agent: Agent, start: Start) -> Started {
    start.of(agent).expect("a start")
}

fn file(name: &str) -> String {
    std::path::Path::new(FOLDER).join(name).to_string_lossy().into_owned()
}

fn guard() -> Denials {
    let guard = Guard {
        name: "kill",
        what: "kills by name".into(),
        claude: vec!["Bash(pkill:*)".into(), "Bash(kill * 0)".into()],
        opencode: vec!["pkill*".into(), "kill * 0".into()],
        gemini: vec![
            Refused::Beginning(vec!["pkill".into(), "sudo pkill".into()]),
            Refused::Expression(r#"([^"]*[;&|] *)?kill 0( |"|$)"#.into()),
        ],
    };
    [guard].into_iter().collect()
}

#[test]
fn each_goes_on_with_its_own_flag() {
    let of = |agent, conversation| {
        let start = Start { conversation, folder: FOLDER, ..Start::default() };
        let mut started = start.of(agent).map_err(|why| match why {
            NotStarted::Conversation(why) => why,
            NotStarted::NotIsolated(why) => panic!("nobody asked for it: {why}"),
        })?;
        // pi's file, which it always has.
        started.words.retain(|it| it != "-e" && !it.ends_with(".ts"));
        Ok(words(&started).join(" "))
    };
    for (agent, last, choose) in [
        (Agent::Claude, "claude --continue", "claude --resume"),
        (Agent::Codex, "codex resume --last", "codex resume"),
        (Agent::Opencode, "opencode --continue", "opencode"),
        (Agent::Pi, "pi --continue", "pi --resume"),
        (Agent::Gemini, "gemini --resume latest", "gemini"),
    ] {
        assert_eq!(of(agent, Conversation::New).as_deref(), Ok(agent.command()));
        assert_eq!(of(agent, Conversation::Last).as_deref(), Ok(last));
        assert_eq!(of(agent, Conversation::Choose).as_deref(), Ok(choose));
        assert_eq!(has_list(agent), choose != agent.command());
    }
    let named = |agent, name: &str| of(agent, Conversation::Named(name.into()));
    assert_eq!(named(Agent::Claude, CLAUDE), Ok(format!("claude --resume {CLAUDE}")));
    assert_eq!(named(Agent::Codex, CLAUDE), Ok(format!("codex resume {CLAUDE}")));
    assert_eq!(named(Agent::Opencode, "ses_4Fz0"), Ok("opencode --session ses_4Fz0".into()));
    assert_eq!(named(Agent::Gemini, CLAUDE), Err(NoConversation::NotByName));
    // What a program would take for a flag, and what a shell would for more.
    for name in ["", "-c", "--continue", "a; rm -rf ~", "0198f0a2", &format!("{CLAUDE}\n")] {
        assert_eq!(named(Agent::Claude, name), Err(NoConversation::NoName), "{name:?}");
        assert_eq!(named(Agent::Opencode, name), Err(NoConversation::NoName), "{name:?}");
    }
    assert_eq!(named(Agent::Opencode, "ses_"), Err(NoConversation::NoName));
}

#[test]
fn claude_code_has_all_of_it_and_the_denials_last() {
    let started = of(
        Agent::Claude,
        Start {
            conversation: Conversation::Named(CLAUDE.into()),
            mode: Some("acceptEdits"),
            words: vec![
                "--model".into(),
                "opus".into(),
                "--add-dir".into(),
                "/repo/my shop".into(),
            ],
            tools: Some(TOOLS),
            settings: Some("{}".into()),
            denials: guard(),
            folder: FOLDER,
            ..Start::default()
        },
    );
    let settings = file("claude-hooks.json");
    assert_eq!(
        words(&started),
        [
            "claude",
            "--resume",
            CLAUDE,
            "--permission-mode",
            "acceptEdits",
            "--model",
            "opus",
            "--add-dir",
            "/repo/my shop",
            "--mcp-config",
            "/support/mcp/pane-1.json",
            "--settings",
            &settings,
            "--disallowedTools",
            "Bash(pkill:*),Bash(kill * 0)",
        ]
    );
    assert!(started.variables.is_empty());
    assert_eq!(started.files, [File { path: settings, text: "{}".into() }]);
    assert_eq!(started.unguarded, None);
}

#[test]
fn his_own_settings_are_not_taken_from_him() {
    for own in [vec!["--settings", "/his.json"], vec!["--settings=/his.json"]] {
        let words = own.iter().map(|it| it.to_string()).collect();
        let settings = Some("{}".into());
        let start = Start { words, settings, folder: FOLDER, ..Start::default() };
        let started = of(Agent::Claude, start);
        assert_eq!(started.words, own);
        assert!(started.files.is_empty());
    }
}

#[test]
fn codex_reads_its_tools_from_two_settings() {
    let start = |mode| Start { mode, tools: Some(TOOLS), folder: FOLDER, ..Start::default() };
    let tools = [
        "-c",
        r#"mcp_servers.overterm-browser.url="http://127.0.0.1:4100/mcp/pane-1""#,
        "-c",
        r#"mcp_servers.overterm-browser.bearer_token_env_var="OVERTERM_MCP_TOKEN""#,
    ];
    let with = |mode| {
        let started = of(Agent::Codex, start(Some(mode)));
        let words = words(&started).join("\n");
        words
            .strip_prefix("codex\n")
            .and_then(|it| it.strip_suffix(&tools.join("\n")))
            .map(|it| it.trim_end().replace('\n', " "))
    };
    assert_eq!(with("default").as_deref(), Some(""));
    assert_eq!(with("read-only").as_deref(), Some("--sandbox read-only"));
    assert_eq!(
        with("untrusted").as_deref(),
        Some("--sandbox read-only --ask-for-approval on-request")
    );
    assert_eq!(
        with("auto").as_deref(),
        Some("--sandbox workspace-write --ask-for-approval on-request")
    );
    assert_eq!(with("--yolo").as_deref(), Some(""), "not one of those there are");
    // What is after the name is TOML.
    for word in tools.iter().filter(|it| **it != "-c") {
        let (_, value) = word.split_once('=').unwrap();
        assert!(toml::from_str::<toml::Table>(&format!("value = {value}")).is_ok(), "{word}");
    }
}

#[test]
fn no_mode_does_away_with_asking() {
    for agent in Agent::ALL {
        let modes = modes(agent);
        assert!(modes.first().is_none_or(|it| it.name == "default" && it.words.is_empty()));
        for word in modes.iter().flat_map(|it| it.words) {
            for skips in ["dangerously", "bypass", "yolo", "danger-full-access", "never"] {
                assert!(!word.contains(skips), "{agent:?}: {word}");
            }
        }
    }
}

#[test]
fn opencode_has_its_tools_and_denials_in_its_environment() {
    let start = Start {
        tools: Some(TOOLS),
        denials: guard(),
        folder: FOLDER,
        conversation: Conversation::Last,
        ..Start::default()
    };
    let started = of(Agent::Opencode, start.clone());
    assert_eq!(words(&started), ["opencode", "--continue"]);
    let variable = |name: &str| {
        let found = started.variables.iter().find(|(it, _)| *it == name).expect(name);
        found.1.clone()
    };
    let config: Value = serde_json::from_str(&variable("OPENCODE_CONFIG_CONTENT")).unwrap();
    assert_eq!(
        config,
        json!({"mcp": {"overterm-browser": {
            "type": "remote", "enabled": true, "url": "{env:OVERTERM_MCP_URL}",
            "headers": {"Authorization": "Bearer {env:OVERTERM_MCP_TOKEN}"},
        }}})
    );
    assert_eq!(variable("OPENCODE_PERMISSION"), r#"{"bash":{"pkill*":"deny","kill * 0":"deny"}}"#);

    // What he has there himself stays, and the last rule counts.
    let with = |permission| {
        let start =
            Start { permission: Some(permission), config_content: Some("{}"), ..start.clone() };
        of(Agent::Opencode, start).variables
    };
    let deny = r#""kill * 0":"deny""#;
    for (his, all) in [
        (
            r#"{"edit":"ask","bash":{"z *":"ask","pkill*":"allow","a *":"deny"},"webfetch":"deny"}"#,
            format!(
                r#"{{"edit":"ask","webfetch":"deny","bash":{{"z *":"ask","a *":"deny","pkill*":"deny",{deny}}}}}"#
            ),
        ),
        (r#"{"bash":"ask"}"#, format!(r#"{{"bash":{{"*":"ask","pkill*":"deny",{deny}}}}}"#)),
        ("not json", format!(r#"{{"bash":{{"pkill*":"deny",{deny}}}}}"#)),
    ] {
        assert_eq!(with(his), [("OPENCODE_PERMISSION", all)], "{his}");
    }
}

#[test]
fn gemini_reads_files_of_overterms() {
    let start = Start { tools: Some(TOOLS), denials: guard(), folder: FOLDER, ..Start::default() };
    let started = of(Agent::Gemini, start.clone());
    let (defaults, policy) = (file("gemini-defaults-mcp.json"), file("gemini-kill-deny.toml"));
    assert_eq!(words(&started), ["gemini", "--admin-policy", &policy]);
    assert_eq!(started.variables, [("GEMINI_CLI_SYSTEM_DEFAULTS_PATH", defaults.clone())]);
    let text = |path: &str| &started.files.iter().find(|it| it.path == path).unwrap().text;
    assert_eq!(
        serde_json::from_str::<Value>(text(&defaults)).unwrap(),
        json!({
            "general": {"enableNotifications": true, "notificationMethod": "osc777"},
            "mcpServers": {"overterm-browser": {
                "httpUrl": "${OVERTERM_MCP_URL}",
                "headers": {"Authorization": "Bearer ${OVERTERM_MCP_TOKEN}"},
            }},
        })
    );
    let rules: toml::Table = toml::from_str(text(&policy)).unwrap();
    let rule = |refused: (&str, toml::Value)| {
        toml::Value::Table(
            [
                ("toolName", "run_shell_command".into()),
                refused,
                ("decision", "deny".into()),
                ("priority", 900.into()),
            ]
            .map(|(name, value)| (name.to_owned(), value))
            .into_iter()
            .collect(),
        )
    };
    let expected = vec![
        rule(("commandPrefix", vec!["pkill", "sudo pkill"].into())),
        rule(("commandRegex", r#"([^"]*[;&|] *)?kill 0( |"|$)"#.into())),
    ];
    assert_eq!(rules["rule"], toml::Value::Array(expected));

    // An administrator's come first, and there is no place beside them.
    let admin = Start { has_system_defaults: true, has_system_policies: true, ..start.clone() };
    let started = of(Agent::Gemini, admin);
    assert_eq!((words(&started).len(), started.variables.len(), started.files.len()), (1, 0, 0));
    assert_eq!(
        started.unguarded.as_deref(),
        Some(
            "Gemini CLI reads an administrator's policies here and no others: \
             kills by name aren't blocked for this launch"
        )
    );
    let plain = of(Agent::Gemini, Start { folder: FOLDER, ..Start::default() });
    assert_eq!(plain.files[0].path, file("gemini-defaults.json"));
    assert!(!plain.files[0].text.contains("mcpServers"));
}

#[test]
fn pi_is_told_to_say_when_it_waits() {
    let start = Start { tools: Some(TOOLS), denials: guard(), folder: FOLDER, ..Start::default() };
    let started = of(Agent::Pi, start);
    assert_eq!(words(&started), ["pi", "-e", &file("pi-notify.ts")]);
    assert!(started.files[0].text.contains(r"\x1b]777;notify;pi;Ready for input\x07"));
    assert_eq!(
        started.unguarded.as_deref(),
        Some("pi has no per-command deny: kills by name aren't blocked for this launch")
    );
    let free = of(Agent::Codex, Start { folder: FOLDER, ..Start::default() });
    assert_eq!(free.unguarded, None, "nothing is refused it");
}

/// The key is in the pane's environment. A word is read by everybody who lists the
/// programs that run.
#[test]
fn no_key_is_in_what_is_run() {
    for agent in Agent::ALL {
        let start =
            Start { tools: Some(TOOLS), denials: guard(), folder: FOLDER, ..Start::default() };
        let started = format!("{:?}", of(agent, start));
        for (at, _) in started.match_indices("OVERTERM_MCP_TOKEN") {
            assert!(!started[at..].starts_with("OVERTERM_MCP_TOKEN="), "{agent:?}");
        }
    }
}

#[test]
fn each_goes_on_with_its_own_conversation() {
    let kept = |agent, folder: &str, had| Kept { agent, folder: folder.into(), had };
    let named = |name: &str| Had::Named(name.into());
    let other = "0198f0a2-7c1e-7d10-9b4e-2f1c3d4e5f61";
    use Conversation::{Choose, Last, Named, New};
    for (all, expected) in [
        (vec![kept(Agent::Claude, "/shop", named(CLAUDE))], vec![Named(CLAUDE.into())]),
        (vec![kept(Agent::Codex, "/shop", Had::Unknown)], vec![Last]),
        // Another folder's, or another agent's, takes nothing from it.
        (
            vec![
                kept(Agent::Codex, "/shop", Had::Unknown),
                kept(Agent::Codex, "/blog", Had::Unknown),
                kept(Agent::Gemini, "/shop", Had::Unknown),
            ],
            vec![Last, Last, Last],
        ),
        // The folder's last may be the other's.
        (
            vec![
                kept(Agent::Claude, "/shop", named(CLAUDE)),
                kept(Agent::Claude, "/shop/", Had::Unknown),
                kept(Agent::Claude, "/shop", named(other)),
            ],
            vec![Named(CLAUDE.into()), Choose, Named(other.into())],
        ),
        (vec![kept(Agent::Codex, "/shop", Had::Unknown); 2], vec![Choose, Choose]),
        // No list to pick from.
        (vec![kept(Agent::Gemini, "/shop", Had::Unknown); 3], vec![Last, New, New]),
        // One conversation in two panes, and a name that is none.
        (vec![kept(Agent::Claude, "/shop", named(CLAUDE)); 2], vec![Named(CLAUDE.into()), Choose]),
        (vec![kept(Agent::Claude, "/shop", named("-c"))], vec![Last]),
        // Of these it is the one it was started with, and it may have begun another since.
        (vec![kept(Agent::Opencode, "/shop", named("ses_1a"))], vec![Last]),
        (
            vec![
                kept(Agent::Opencode, "/shop", named("ses_1a")),
                kept(Agent::Opencode, "/shop", Had::Nothing),
                kept(Agent::Opencode, "/blog", named("ses_2b")),
                kept(Agent::Claude, "/shop", named(CLAUDE)),
            ],
            vec![Last, New, Last, Named(CLAUDE.into())],
        ),
        // The folder's last may be the other's there: each keeps what is known of it.
        (
            vec![
                kept(Agent::Opencode, "/shop", named("ses_1a")),
                kept(Agent::Opencode, "/shop", named("ses_2b")),
            ],
            vec![Named("ses_1a".into()), Named("ses_2b".into())],
        ),
        // Nothing was asked of the one, so the other's is the folder's last.
        (
            vec![
                kept(Agent::Claude, "/shop", Had::Nothing),
                kept(Agent::Claude, "/shop", Had::Unknown),
            ],
            vec![New, Last],
        ),
    ] {
        assert_eq!(restored(&all), expected, "{all:?}");
    }
}

#[test]
fn what_a_person_writes_is_read_as_a_shell_would() {
    let variable = |name: &str| match name {
        "HOME" => Some("/home/me".to_owned()),
        "WORK" => Some("my work".to_owned()),
        _ => None,
    };
    let read = |text: &str| overterm_agents::start::words(text, false, variable);
    let is = |text: &str, expected: &[&str]| {
        assert_eq!(
            read(text).as_deref(),
            Ok(&expected.iter().map(|it| it.to_string()).collect::<Vec<_>>()[..]),
            "{text}"
        );
    };
    is("", &[]);
    is("  --model  opus\n--verbose ", &["--model", "opus", "--verbose"]);
    is(r#"--name 'a b' "c \"d\"" e\ f ''"#, &["--name", "a b", "c \"d\"", "e f", ""]);
    is(r#"-c 'x="$HOME"' "back\slash""#, &["-c", "x=\"$HOME\"", "back\\slash"]);
    is(
        "--add-dir ~/work ~ a~b '~' ~me",
        &["--add-dir", "/home/me/work", "/home/me", "a~b", "~", "~me"],
    );
    is(
        r#"$HOME/x "${WORK}/y" $WORK $NONE- $ 5$"#,
        &["/home/me/x", "my work/y", "my work", "-", "$", "5$"],
    );
    is("--model opus; rm -rf x | y", &["--model", "opus;", "rm", "-rf", "x", "|", "y"]);
    is(r"\$HOME \`", &["$HOME", "`"]);
    assert_eq!(read("--name 'a"), Err(NoWords::Open('\'')));
    assert_eq!(read("--name $(whoami)"), Err(NoWords::Command));
    assert_eq!(read("--name \"`whoami`\""), Err(NoWords::Command));

    let read = |text: &str| overterm_agents::start::words(text, true, variable);
    let expected = ["--add-dir", r"C:\my work\shop", r"D:\x"].map(str::to_owned);
    assert_eq!(read(r#"--add-dir "C:\my work\shop" D:\x"#).as_deref(), Ok(&expected[..]));
}

#[test]
fn one_that_was_started_by_hand_has_no_tools() {
    let words = |it: &str| it.split(' ').map(str::to_owned).collect::<Vec<_>>();
    let lacks = |agent, line, is_ours| lacks_tools(agent, &words(line), is_ours);
    assert!(lacks(Agent::Claude, "claude --model opus", false));
    assert!(!lacks(Agent::Claude, "claude --mcp-config /x", false));
    assert!(!lacks_tools(Agent::Claude, &[], false), "nothing was read of it");
    assert!(lacks(Agent::Codex, "codex", true));
    assert!(!lacks(Agent::Codex, "codex -c mcp_servers.overterm-browser.url=x", false));
    assert!(lacks(Agent::Gemini, "node gemini", false));
    assert!(!lacks(Agent::Opencode, "opencode", true));
    assert!(!lacks(Agent::Pi, "pi", false), "it takes none");
}
