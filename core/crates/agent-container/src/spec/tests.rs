use super::*;

const REPOSITORY: &str = "/Users/me/workspace/shop";
const USERS_HOME: &str = "/Users/me";

fn checkout() -> Checkout {
    Checkout {
        worktree: format!("{REPOSITORY}/.worktrees/feat-x"),
        own: format!("{REPOSITORY}/.git/worktrees/feat-x"),
        shared: format!("{REPOSITORY}/.git"),
        writable: vec!["objects", "refs", "logs"],
    }
}

fn spec() -> Spec {
    Spec {
        name: "overterm-preview-shop-feat-x".into(),
        image: crate::IMAGE.into(),
        checkout: checkout(),
        task: "feat/x".into(),
        identity: Some(Identity { name: "Ada Ünal".into(), email: "ada@example.com".into() }),
        tools: format!(
            "{USERS_HOME}/Library/Application Support/Overterm Preview/agent-containers/x/mcp"
        ),
        limits: Limits::of(Some(10), Some(16 << 30)),
        ports: vec![3000, 3001],
        network: Network::Open,
        owner: "0123456789ab".into(),
        home: USERS_HOME.into(),
    }
}

fn names(environment: &[String]) -> Vec<&str> {
    environment.iter().map(|it| it.split('=').next().unwrap()).collect()
}

#[test]
fn git_has_what_a_commit_writes_and_nothing_that_it_runs() {
    let mounts = spec().mounts();
    let (shared, own) = (checkout().shared, checkout().own);
    let is_read_only = |path: &str| {
        let found = mounts.iter().find(|it| it.source == path);
        found.unwrap_or_else(|| panic!("{path} isn't there")).is_read_only
    };
    // `config`, `hooks`, `info`, other worktrees, and a `commondir` that isn't there yet.
    assert!(is_read_only(&shared));
    for part in ["objects", "refs", "logs"] {
        assert!(!is_read_only(&format!("{shared}/{part}")), "{part}");
    }
    assert!(!is_read_only(&checkout().worktree));
    assert!(!is_read_only(&own));
    for file in ["commondir", "gitdir", "config.worktree"] {
        assert!(is_read_only(&format!("{own}/{file}")), "{file}");
    }
    assert!(is_read_only(&format!("{}/.git", checkout().worktree)));
    // A folder before what lies over a part of it.
    for (at, mount) in mounts.iter().enumerate() {
        let over = mounts[..at].iter().filter(|it| inside(&it.source, &mount.source));
        assert_eq!(over.count(), 0, "{} hides what was there", mount.source);
    }
    // At the paths that they have here, and nothing else of the home folder's.
    let (tools, git): (Vec<_>, Vec<_>) = mounts.iter().partition(|it| it.target == TOOLS);
    assert!(git.iter().all(|it| it.source == it.target && inside(&it.source, REPOSITORY)));
    assert!(tools.len() == 1 && tools[0].is_read_only);
    assert_eq!(spec().refusal(), None);
}

#[test]
fn the_home_folder_keys_and_sockets_are_refused() {
    let refuses = |change: &dyn Fn(&mut Spec)| {
        let mut spec = spec();
        change(&mut spec);
        assert_eq!(spec.refusal().is_some(), spec.body().is_err());
        spec.refusal()
    };
    let works_in = |worktree: &str| refuses(&|it| it.checkout.worktree = worktree.to_owned());
    for folder in [
        "/",
        "/Users",
        USERS_HOME,
        "/users/ME",
        "/Users/me/.ssh/keys",
        "/Users/me/.SSH",
        "/Users/me/.aws",
        "/Users/me/.kube/x",
        "/Users/me/.config",
        "/Users/me/.config/gh",
        "/Users/me/.config/gcloud/x",
        "/Users/me/.docker/run",
        "/Users/me/.claude/worktrees/x",
        "/Users/me/.codex",
        "/Users/me/.gnupg",
        "/Users/me/Library/Keychains",
        "/Users/me/Library",
        "/var/run",
        "/private/var/run/x",
        "/Users/me/x/docker.sock",
        "relative/path",
        "/Users/me/workspace/../.ssh",
        "/Users/me//workspace/x",
        "/Users/me/workspace/x\ny",
    ] {
        assert!(works_in(folder).is_some(), "{folder:?} is given");
    }
    assert_eq!(works_in("/Users/me/workspace/shop-2"), None);
    assert!(refuses(&|it| it.tools = "/Users/me/.docker/run".into()).is_some());
    assert!(refuses(&|it| it.name = "-rm".into()).is_some());
    assert!(refuses(&|it| it.image = String::new()).is_some());
    assert!(refuses(&|it| it.image = "--privileged".into()).is_some());
    assert!(refuses(&|it| it.ports = vec![0]).is_some());
    assert!(refuses(&|it| it.home = String::new()).is_some());
    let name = |name: &str| {
        let identity = Identity { name: name.into(), email: "a@b".into() };
        refuses(&|it| it.identity = Some(identity.clone()))
    };
    assert!(name("a\nb").is_some());
}

#[test]
fn only_a_worktree_beside_its_repository() {
    let mut spec = spec();
    // The main worktree: there the agent could move the git folder away.
    spec.checkout = Checkout {
        worktree: REPOSITORY.into(),
        own: format!("{REPOSITORY}/.git"),
        shared: format!("{REPOSITORY}/.git"),
        writable: vec!["objects", "refs"],
    };
    assert!(spec.refusal().unwrap().contains("not for the repository’s own folder"));
    // A submodule's: its `.git` says where its folder is, and that is its whole folder.
    spec.checkout.worktree = format!("{REPOSITORY}/vendor/lib");
    assert!(spec.refusal().is_some());
    spec.checkout = Checkout { own: "/elsewhere/.git/worktrees/x".into(), ..checkout() };
    assert!(spec.refusal().unwrap().contains("isn’t in its repository’s"));
    spec.checkout = Checkout { worktree: format!("{REPOSITORY}/.git/x"), ..checkout() };
    assert!(spec.refusal().is_some());
}

#[test]
fn the_environment_is_a_closed_set_without_a_key() {
    let mut spec = spec();
    for network in Network::ALL {
        spec.network = network;
        let environment = spec.environment();
        assert!(names(&environment).iter().all(|it| VARIABLES.contains(it)));
    }
    for name in [
        "ANTHROPIC_API_KEY",
        "CLAUDE_CODE_OAUTH_TOKEN",
        "GH_TOKEN",
        "SSH_AUTH_SOCK",
        "DOCKER_HOST",
        "KUBECONFIG",
        "OVERTERM_MCP_TOKEN",
        "AWS_PROFILE",
        "PATH",
    ] {
        assert!(!VARIABLES.contains(&name), "{name}");
    }
    let environment = spec.environment();
    for told in [
        "HOME=/home/agent",
        "TERM_PROGRAM=ghostty",
        "CLAUDE_CONFIG_DIR=/home/agent/.claude",
        "GIT_AUTHOR_NAME=Ada Ünal",
        "GIT_COMMITTER_EMAIL=ada@example.com",
    ] {
        assert!(environment.iter().any(|it| it == told), "{told}");
    }
    spec.identity = None;
    assert!(!spec.environment().iter().any(|it| it.starts_with("GIT_")));
}

#[test]
fn what_the_engine_is_asked_to_make() {
    let body = spec().body().unwrap();
    assert_eq!(body["User"], "1000:1000");
    assert_eq!(body["Image"], crate::IMAGE);
    assert_eq!(body["Cmd"], json!(["sleep", "infinity"]));
    assert_eq!(body["WorkingDir"], checkout().worktree);
    assert_eq!(body["Labels"][LABEL], "1");
    assert_eq!(body["Labels"][OWNER], "0123456789ab");
    assert_eq!(body["Labels"][WORKTREE], checkout().worktree);
    assert_eq!(body["Labels"][super::REPOSITORY], REPOSITORY);
    assert_eq!(body["Labels"][TASK], "feat/x");
    let host = &body["HostConfig"];
    assert_eq!(host["Init"], true);
    assert_eq!(host["CapDrop"], json!(["ALL"]));
    assert_eq!(host["SecurityOpt"], json!(["no-new-privileges"]));
    assert_eq!(host["Memory"], 4_i64 << 30);
    assert_eq!(host["MemorySwap"], host["Memory"]);
    assert_eq!(host["NanoCpus"], 4_000_000_000_i64);
    assert_eq!(host["PidsLimit"], 2048);
    assert_eq!(host["NetworkMode"], "bridge");
    for absent in ["Binds", "Privileged", "CapAdd", "Devices", "PidMode", "IpcMode", "UsernsMode"] {
        assert!(host[absent].is_null(), "{absent}");
    }
    let bound = json!([{"HostIp": "127.0.0.1", "HostPort": "3000"}]);
    assert_eq!(host["PortBindings"]["3000/tcp"], bound);
    let mounts = host["Mounts"].as_array().unwrap();
    let of = |kind: &str| mounts.iter().filter(|it| it["Type"] == kind).collect::<Vec<_>>();
    assert_eq!(of("bind").len(), spec().mounts().len());
    // His own folders of Claude Code and Codex are never there: a volume stands for each.
    let logins = of("volume");
    assert_eq!(logins.len(), 2);
    assert_eq!(logins[0]["Target"], "/home/agent/.claude");
    assert_eq!(logins[0]["VolumeOptions"]["Labels"][LOGIN], "1");
    let text = body.to_string();
    for never in ["docker.sock", "/.ssh", "TOKEN", "/Users/me/.claude", "/Users/me/.codex"] {
        assert!(!text.contains(never), "{never}");
    }
}

#[test]
fn a_held_network_is_its_own_and_publishes_nothing() {
    for network in [Network::Internet, Network::Allowed] {
        let spec = Spec { network, ..spec() };
        let body = spec.body().unwrap();
        let host = &body["HostConfig"];
        assert_eq!(host["NetworkMode"], "overterm-preview-shop-feat-x-net");
        assert_eq!(host["PortBindings"], json!({}));
        assert_eq!(body["ExposedPorts"], json!({}));
        let environment = spec.environment();
        for name in ["HTTPS_PROXY", "HTTP_PROXY", "https_proxy", "http_proxy"] {
            assert!(environment.contains(&format!("{name}=http://egress:3128")), "{name}");
        }
        assert!(!body.to_string().contains("host.docker.internal"));
        let line = spec.to_string();
        assert!(line.contains(" --network overterm-preview-shop-feat-x-net "), "{line}");
        assert!(!line.contains(" -p "), "{line}");
    }
}

#[test]
fn a_login_is_its_repositorys() {
    let of = |repository: &str| {
        let checkout = Checkout { shared: format!("{repository}/.git"), ..checkout() };
        Spec { checkout, ..spec() }.logins().map(|it| it.0)
    };
    let [claude, codex] = of(REPOSITORY);
    assert!(claude.starts_with("overterm-preview-claude-shop-"), "{claude}");
    assert!(is_name(&claude) && is_name(&codex) && claude != codex);
    assert_eq!(of(REPOSITORY), of(REPOSITORY));
    assert_ne!(of(REPOSITORY), of("/Users/me/other/shop"));
}

#[test]
fn a_name_is_dockers_and_nobody_elses() {
    let none = |_: &str| false;
    assert_eq!(
        name(REPOSITORY, "feat/Cosign signing", none),
        "overterm-preview-shop-feat-cosign-signing"
    );
    let taken = ["overterm-preview-shop-feat-x", "overterm-preview-shop-feat-x-2"];
    let third = name(REPOSITORY, "feat/x", |it| taken.contains(&it));
    assert_eq!(third, "overterm-preview-shop-feat-x-3");
    assert_eq!(name("/r/日本", "😀nal", none), "overterm-preview-x-nal");
    for branch in ["a/".repeat(80), "abc".repeat(40)] {
        let first = name(REPOSITORY, &branch, none);
        let second = name(REPOSITORY, &branch, |it| it == first);
        assert!(is_name(&first) && first.len() <= 60, "{first}");
        assert!(is_name(&second) && second.len() <= 60 && second != first, "{second}");
    }
    assert!(!is_name("-x") && !is_name("a b") && !is_name("") && !is_name("a/b"));
}

#[test]
fn no_agent_takes_all_of_the_machine() {
    let of = |cpus, memory| Limits::of(cpus, memory);
    let limits = |memory, cpus| Limits { memory, cpus, processes: 2048 };
    assert_eq!(of(Some(10), Some(16 << 30)), limits(4 << 30, 4));
    assert_eq!(of(Some(2), Some(4 << 30)), limits(2 << 30, 1));
    assert_eq!(of(Some(1), Some(1 << 29)), limits(1 << 30, 1));
    assert_eq!(of(None, None), limits(2 << 30, 2));
}

#[test]
fn as_docker_run_has_it() {
    let mut spec = spec();
    spec.checkout.worktree = "/Users/me/my work/shop,1".into();
    let line = spec.to_string();
    assert!(
        line.starts_with(
            "docker run -d --name overterm-preview-shop-feat-x --init --user 1000:1000 "
        ),
        "{line}"
    );
    for part in [
        "--cap-drop ALL --security-opt no-new-privileges --memory 4294967296",
        // A comma in a path: a field of its own, and then a word of the shell's.
        r#"--mount 'type=bind,"source=/Users/me/my work/shop,1","target=/Users/me/my work/shop,1"'"#,
        "-p 127.0.0.1:3000:3000",
    ] {
        assert!(line.contains(part), "{part}: {line}");
    }
    assert!(line.ends_with(&format!("{} sleep infinity", crate::IMAGE)), "{line}");
}
