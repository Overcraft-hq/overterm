//! Who is held, who isn't and what is said of it; and that the real Codex refuses its
//! commands what it is told to, where `OVERTERM_CODEX` says where it is.

use overterm_activity::agent::Agent;
use overterm_agents::isolation::{
    Asked, Isolation, Lack, Repository, System, Walls, credentials, linux_lacks, offered,
};
use overterm_agents::start::{NotStarted, Start, Started};

const SHARED: &str = "/r/shop/.git";
const OWN: &str = "/r/shop/.git/worktrees/api";

fn start(
    agent: Agent,
    system: System,
    change: impl FnOnce(&mut Start<'_>, &mut Asked<'_>),
) -> Result<Started, NotStarted> {
    let (credentials, others) = (["/home/a/.ssh".to_owned()], ["/r/shop-web".to_owned()]);
    let repository = Some(Repository { shared: SHARED, own: Some(OWN) });
    let walls = Walls { repository, credentials: &credentials, others: &others, has_ports: true };
    let mut asked = Asked { walls, system, lacks: None, anyway: false };
    let mut start = Start { folder: "/files", ..Start::default() };
    change(&mut start, &mut asked);
    start.isolated = Some(asked);
    start.of(agent)
}

fn why(started: Result<Started, NotStarted>) -> String {
    started.unwrap_err().to_string()
}

fn words(words: &[&str]) -> Vec<String> {
    words.iter().map(|it| it.to_string()).collect()
}

#[test]
fn codex_is_given_its_walls() {
    let started = start(Agent::Codex, System::Mac, |start, _| start.mode = Some("auto")).unwrap();
    let expected = [
        "--ask-for-approval",
        "on-request",
        "-c",
        r#"permissions.overterm.extends=":workspace""#,
        "-c",
        r#"permissions.overterm.filesystem={"/r/shop/.git"="write","/r/shop/.git/worktrees/api"="write","/r/shop/.git/config"="read","/r/shop/.git/hooks"="read","/r/shop/.git/info"="read","/home/a/.ssh"="deny","/r/shop-web"="deny"}"#,
        "-c",
        "permissions.overterm.network.enabled=true",
        "-c",
        r#"default_permissions="overterm""#,
        "-c",
        r#"shell_environment_policy.filters.OVERTERM_MCP_TOKEN="exclude""#,
    ];
    assert_eq!(started.words, expected);
    assert_eq!(started.isolation.label(), Some("Isolated"));
    assert!(started.isolation.help().unwrap().contains("can't read your credentials"));
    assert_eq!(started.isolation.told(), None, "one that is held is told nothing");
    for setting in expected.iter().filter(|it| it.contains('=')) {
        toml::from_str::<toml::Table>(setting).unwrap_or_else(|error| panic!("{setting}: {error}"));
    }
}

/// What the person chose is stricter in one thing and looser in another: it stays, and
/// is said.
#[test]
fn codex_that_only_reads_keeps_its_own_sandbox() {
    for mode in ["read-only", "untrusted"] {
        let started =
            start(Agent::Codex, System::Linux, |start, _| start.mode = Some(mode)).unwrap();
        assert_eq!(started.words[..2], ["--sandbox", "read-only"]);
        assert!(!started.words.iter().any(|word| word.contains("default_permissions")));
        assert_eq!(started.isolation.label(), Some("Isolated, but credentials can be read"));
    }
}

#[test]
fn nobody_is_started_who_was_to_be_held_and_cant_be() {
    for agent in Agent::ALL {
        for system in [System::Mac, System::Linux, System::Windows] {
            let is_held = agent == Agent::Codex && system != System::Windows;
            let started = start(agent, system, |_, _| {});
            assert_eq!(started.is_ok(), is_held, "{agent:?} on {system:?}");
            if is_held {
                continue;
            }
            assert!(why(started).starts_with("not isolated: "));
            // The person starts it all the same, and its pane goes on saying so.
            let started = start(agent, system, |_, asked| asked.anyway = true).unwrap();
            assert_eq!(started.isolation.label(), Some("Not isolated"));
            assert!(started.isolation.told().is_some());
            let plain = Start { folder: "/files", ..Start::default() }.of(agent).unwrap();
            assert_eq!(started.words, plain.words, "nothing that looks like a sandbox");
            assert_eq!(plain.isolation, Isolation::NotAsked);
            assert_eq!((plain.isolation.label(), plain.isolation.told()), (None, None));
        }
    }
    assert_eq!(offered(Agent::Opencode), Err("opencode has no sandbox of its own"));
    assert_eq!(offered(Agent::Pi), Err("pi has no sandbox of its own"));
}

#[test]
fn what_the_computer_lacks_is_said_with_what_helps() {
    let lack = linux_lacks(Agent::Codex, false, false, false).unwrap();
    let lacking = |asked: &mut Asked<'_>| asked.lacks = Some(lack);
    let said = why(start(Agent::Codex, System::Linux, |_, asked| lacking(asked)));
    assert_eq!(said, "not isolated: this system doesn't let programs make namespaces");
    let started = start(Agent::Codex, System::Linux, |_, asked| {
        lacking(asked);
        asked.anyway = true;
    });
    assert!(started.unwrap().isolation.help().unwrap().contains("AppArmor"));

    let lacks = |agent, bubblewrap, socat| {
        linux_lacks(agent, bubblewrap, socat, true).map(|Lack { why, .. }| why)
    };
    assert_eq!(lacks(Agent::Codex, false, false), None, "it brings its own");
    assert_eq!(lacks(Agent::Claude, false, true), Some("bubblewrap isn't installed"));
    assert_eq!(lacks(Agent::Claude, true, false), Some("socat isn't installed"));
    assert_eq!(lacks(Agent::Claude, true, true), None);
}

#[test]
fn his_own_words_decide_before_overterms() {
    let codex = |his: &[&str]| {
        start(Agent::Codex, System::Mac, |start, _| start.words = words(his)).map(|_| ())
    };
    for his in [
        &["--yolo"][..],
        &["--full-auto"],
        &["-s", "read-only"],
        &["-sread-only"],
        &["--sandbox=workspace-write"],
        &["--dangerously-bypass-approvals-and-sandbox"],
        &["-p", "mine"],
        &["-c", "sandbox_mode=\"danger-full-access\""],
        &["--config=default_permissions=\"mine\""],
        &["-csandbox_workspace_write.network_access=true"],
        &["--config", "permissions.mine.extends=\":workspace\""],
    ] {
        let said = codex(his).unwrap_err().to_string();
        assert!(said.contains("your own words for Codex have"), "{his:?}: {said}");
    }
    for his in [&["--model", "gpt"][..], &["-c", "model=\"sandbox_mode\""], &["--search"]] {
        assert_eq!(codex(his), Ok(()), "{his:?}");
    }
    let claude = start(Agent::Claude, System::Mac, |start, _| {
        start.words = words(&["--settings", "mine.json"]);
    });
    assert!(why(claude).contains("--settings"));
}

#[test]
fn the_persons_keys_are_known_on_each_system() {
    assert!(credentials(System::Mac, "/Users/a").contains(&"/Users/a/Library/Keychains".into()));
    assert!(credentials(System::Linux, "/home/a").contains(&"/home/a/.ssh".into()));
    let windows = credentials(System::Windows, r"C:\Users\a");
    assert!(windows.contains(&r"C:\Users\a\.docker\config.json".into()));
}

/// Codex itself, with a home and a repository that are made up: what its commands are
/// refused, and that the same are allowed without it. `codex sandbox` runs a command as
/// the agent would, and asks no server.
#[cfg(unix)]
#[test]
fn the_real_codex_holds_its_commands() {
    use std::fs;
    use std::path::Path;
    use std::process::{Command, Output};

    use overterm_agents::isolation::{PROFILE, codex};

    let Ok(program) = std::env::var("OVERTERM_CODEX") else {
        eprintln!("skipped: OVERTERM_CODEX doesn't say where Codex is");
        return;
    };
    // Not in the temporary folder, where Codex lets its commands write.
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("isolation");
    _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    let root = root.canonicalize().unwrap();
    let path = |it: &str| root.join(it).to_str().unwrap().to_owned();
    for folder in ["home/.ssh", "home/.codex", "shop"] {
        fs::create_dir_all(root.join(folder)).unwrap();
    }
    fs::write(root.join("home/.ssh/id_made_up"), "made-up-key").unwrap();
    let run = |command: &mut Command, folder: &str| -> Output {
        command
            .current_dir(root.join(folder))
            .env_clear()
            .env("PATH", std::env::var("PATH").unwrap())
            .env("HOME", root.join("home"))
            .env("CODEX_HOME", root.join("home/.codex"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap()
    };
    let git = |folder: &str, words: &[&str]| {
        let done = run(Command::new("git").args(words), folder);
        assert!(done.status.success(), "{words:?}: {}", String::from_utf8_lossy(&done.stderr));
    };
    git("shop", &["init", "-q", "-b", "main"]);
    git("shop", &["config", "user.name", "Acme"]);
    git("shop", &["config", "user.email", "acme@example.invalid"]);
    git("shop", &["commit", "-q", "--allow-empty", "-m", "first"]);
    git("shop", &["worktree", "add", "-q", "../api"]);
    git("shop", &["worktree", "add", "-q", "../web"]);
    fs::write(root.join("web/.env"), "made-up-token").unwrap();

    let (shared, own) = (path("shop/.git"), path("shop/.git/worktrees/api"));
    let (keys, others) = ([path("home/.ssh")], [path("web")]);
    let repository = Some(Repository { shared: &shared, own: Some(&own) });
    let walls = Walls { repository, credentials: &keys, others: &others, has_ports: true };
    let system = if cfg!(target_os = "macos") { System::Mac } else { System::Linux };
    let held = |script: &str| {
        let mut command = Command::new(&program);
        command.args(["sandbox", "--permission-profile", PROFILE]);
        for setting in codex(&walls, system) {
            command.args(["-c", &setting]);
        }
        run(command.args(["--", "/bin/sh", "-c", script]), "api")
    };
    let free = |script: &str| run(Command::new("/bin/sh").args(["-c", script]), "api");

    let works = held("echo there");
    let said = String::from_utf8_lossy(&works.stderr).into_owned();
    assert!(works.status.success() && works.stdout == b"there\n", "it doesn't start: {said}");
    for allowed in [
        "echo hi > file && cat file".to_owned(),
        "git add file && git commit -q -m second".to_owned(),
    ] {
        let done = held(&allowed);
        let said = String::from_utf8_lossy(&done.stderr);
        assert!(done.status.success(), "{allowed}: {said}");
    }
    for refused in [
        format!("cat {}", path("home/.ssh/id_made_up")),
        format!("cat {}", path("web/.env")),
        format!("echo x > {}", path("web/new")),
        format!("echo x > {}", path("home/new")),
        format!("echo x > {shared}/hooks/post-commit"),
        format!("echo x >> {shared}/config"),
    ] {
        let done = held(&refused);
        assert!(!done.status.success(), "it could: {refused}");
        assert!(!String::from_utf8_lossy(&done.stdout).contains("made-up"), "{refused}");
    }
    assert!(!Path::new(&path("web/new")).exists() && !Path::new(&path("home/new")).exists());
    // It was the sandbox: nothing else keeps them from it.
    for command in [format!("cat {}", path("home/.ssh/id_made_up")), "cat ../web/.env".into()] {
        assert!(free(&command).status.success(), "{command}");
    }
}
