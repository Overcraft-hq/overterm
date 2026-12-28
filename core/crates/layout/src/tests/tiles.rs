use super::*;

fn name(command: &str) -> Option<&'static str> {
    Program::of(command).map(|it| it.name)
}

#[test]
fn programs_by_their_command() {
    for (command, expected) in [
        ("vim src/main.rs", "Vim"),
        ("/opt/homebrew/bin/nvim .", "Vim"),
        ("python3.12 app.py", "Python"),
        ("pip3 install x", "Python"),
        ("node test.js", "Node"),
        ("go build ./test", "Go"),
        ("redis-cli -h db", "Database"),
        ("git log", "Git"),
        // Behind wrappers and in chains.
        ("sudo htop", "Monitor"),
        ("NODE_ENV=production node server.js", "Node"),
        ("cd web && pnpm dev", "Node"),
    ] {
        assert_eq!(name(command), Some(expected), "{command}");
    }
    assert_eq!(name("ls -la"), None);
    assert_eq!(name(""), None);
}

#[test]
fn test_runs() {
    for command in [
        "pytest -x",
        "npm test",
        "npm run test:unit",
        "cargo test",
        "cargo +nightly test",
        "go test ./...",
        "make test",
        "python -m pytest",
        "npx vitest",
    ] {
        assert_eq!(name(command), Some("Tests"), "{command}");
    }
}

#[test]
fn letters_are_two_and_no_tint_is_a_warning() {
    for program in Program::all() {
        if let Glyph::Letters(letters) = program.glyph {
            assert_eq!(letters.len(), 2, "{}", program.name);
        }
    }
}

#[test]
fn agents_by_their_command() {
    assert_eq!(Agent::of("claude --continue"), Some(Agent::Claude));
    assert_eq!(Agent::of("cd shop && env A=1 codex resume --last"), Some(Agent::Codex));
    assert_eq!(Agent::of("vim claude.md"), None);
}

#[test]
fn an_agent_of_another_user_isnt_the_persons() {
    assert_eq!(Agent::of_the_person("env A=1 claude"), Some(Agent::Claude));
    assert_eq!(Agent::of("sudo -u build claude"), Some(Agent::Claude));
    assert_eq!(Agent::of_the_person("sudo -u build claude"), None);
    assert_eq!(Agent::of_the_person("vim claude.md"), None);
    assert!(Agent::Claude.takes_a_picture() && !Agent::Opencode.takes_a_picture());
}

#[test]
fn an_agent_is_one_whatever_the_title_says() {
    assert_eq!(Kind::of(Some(Agent::Claude), "ssh build-1", true), Kind::Agent);
}

#[test]
fn another_machine_is_told_by_the_command_and_by_its_prompt() {
    for title in ["ssh build-1", "mosh box", "deploy@build-1:~"] {
        assert_eq!(Kind::of(None, title, false), Kind::Remote, "{title}");
    }
    // A path has an @ in it often enough.
    for title in ["~/src/@scope/pkg", "@", "me@", "@host", "", "zsh"] {
        assert_eq!(Kind::of(None, title, false), Kind::Shell, "{title}");
    }
}

#[test]
fn listening_makes_a_server() {
    assert_eq!(Kind::of(None, "pnpm dev", true), Kind::Server);
    assert_eq!(Kind::of(None, "pnpm dev", false), Kind::Shell);
}

#[test]
fn a_shell_in_a_container() {
    for title in [
        "docker exec -it shop-db-1 sh -c 'command -v bash >/dev/null 2>&1 && exec bash || exec sh'",
        "DOCKER_HOST=unix:///tmp/x.sock docker exec -it api bash",
        "exec env DOCKER_HOST=unix:///tmp/x.sock docker exec -it api bash",
        "docker run --rm -it debian:bookworm-slim",
        "docker compose exec web sh",
        "docker compose run --rm migrate",
        "docker attach api",
        "docker debug api",
        "podman exec -it db psql",
        "docker container exec -it db sh",
        "docker compose --profile jobs -f compose.yaml run --rm migrate",
        "docker compose --file=compose.yaml exec web sh",
        "docker compose -p shop -f '/w/my app/compose.yaml' run --rm web",
        r"docker compose -p 'my app' -f '/w/it'\''s here/compose.yaml' run --rm web",
        r#"docker compose -f "/w/my app/compose.yaml" exec web sh"#,
    ] {
        assert_eq!(Kind::of(None, title, true), Kind::Container, "{title}");
    }
    for title in [
        "docker ps",
        "docker run -d nginx",
        "docker logs -f api",
        "docker compose up -d",
        "dockerd",
        "docker compose -p shop -f /w/shop/compose.yaml watch",
        "docker compose -p run logs -f",
        r"docker compose -f /w/a\ exec up -d",
    ] {
        assert_eq!(Kind::of(None, title, false), Kind::Shell, "{title}");
    }
}

#[test]
fn a_shell_in_a_pod() {
    for title in [
        "kubectl exec -it web-0 -- sh",
        "kubectl --context fake -n shop exec -i web-0 -- sh",
        "KUBECONFIG=/tmp/a /usr/bin/kubectl attach --stdin web-0",
        "kubectl debug -itq web-0",
    ] {
        assert_eq!(Kind::of(None, title, false), Kind::Pod, "{title}");
    }
    for title in ["kubectl exec web-0 -- ls -i", "kubectl get pods", "kubectl -n exec get -i"] {
        assert_eq!(Kind::of(None, title, false), Kind::Shell, "{title}");
    }
}

#[test]
fn what_a_pane_is_comes_first() {
    let of = |agent, command, kind| Tile::of(agent, Program::of(command), kind).map(|it| it.name);
    assert_eq!(of(Some(Agent::Claude), "vim", Kind::Shell), Some("Claude"));
    assert_eq!(of(None, "vim", Kind::Container), Some("Container"));
    assert_eq!(of(None, "pnpm dev", Kind::Server), Some("Node"), "a server by what serves");
    assert_eq!(of(None, "", Kind::Server), Some("Server"));
    assert_eq!(of(None, "", Kind::Shell), None);
}

#[test]
fn two_tiles_at_most_and_a_shell_only_alone() {
    let vim = Program::of("vim").map(Tile::from);
    let node = Program::of("node").map(Tile::from);
    let stack = |panes: &[Option<Tile>]| {
        Tile::stack(panes.iter().copied()).iter().map(|it| it.name).collect::<Vec<_>>()
    };
    assert_eq!(stack(&[None, None]), ["Shell"]);
    assert_eq!(stack(&[None, vim]), ["Vim"], "an idle shell says nothing beside a program");
    assert_eq!(stack(&[vim, vim, node]), ["Vim", "Node"], "each once");
    assert_eq!(stack(&[vim, node, Some(Kind::Server.into())]), ["Vim", "Node"]);
}
