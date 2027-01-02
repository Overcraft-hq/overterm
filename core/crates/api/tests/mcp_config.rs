//! The MCP servers the agents' configs name, and the ones added here,
//! against Swift's `MCPServerConfig`, `TOMLLine` and `MCPAddedServers`
//! (`Tests/Answers/api`, `APIMCPConfigAnswerTests`).

use std::collections::BTreeMap;
use std::fs;
use std::sync::Arc;

use overterm_answers::{load, text};
use overterm_api::import::Json;
use overterm_api::mcp_config::{self, AddedServers, ServerConfig, Source, Transport, toml};
use overterm_platform::secrets::{MemorySecrets, SecretName, SecretStore};
use serde_json::{Value, json};

fn environment() -> BTreeMap<String, String> {
    [
        ("HOST", "mcp.test"),
        ("TOKEN", "t0k"),
        ("HOME", "/Users/x"),
        ("PORT", "7000"),
        ("PKG", "pkg"),
        ("MOD", ""),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v.to_owned()))
    .collect()
}

fn transport(it: &Transport) -> Value {
    match it {
        Transport::Stdio { command, args, env } => {
            json!({ "kind": "stdio", "command": command, "args": args, "env": env, "summary": it.summary() })
        }
        Transport::Http { url, headers } => {
            json!({ "kind": "http", "url": url, "headers": headers, "summary": it.summary() })
        }
        Transport::Sse { url, headers } => {
            json!({ "kind": "sse", "url": url, "headers": headers, "summary": it.summary() })
        }
    }
}

fn server(it: &ServerConfig, checkout: &str) -> Value {
    json!({
        "name": it.name, "source": it.source.raw(), "title": it.source.title(), "id": it.id(), "transport": transport(&it.transport),
        "directory": it.directory.as_ref().map(|dir| dir.replace(checkout, "$CHECKOUT")),
    })
}

#[test]
fn servers_the_agents_configs_name() {
    load("api", "mcp-discover").check(|input| {
        let scratch = tempfile::tempdir().expect("a folder");
        let checkout = scratch.path().join("checkout");
        fs::create_dir_all(&checkout).expect("a checkout");
        let checkout_path = checkout.to_string_lossy().into_owned();
        // As it stands between a JSON file's quotes: on Windows it has backslashes.
        let written = checkout_path.replace('\\', r"\\");
        for (path, text) in input["files"].as_object().expect("files") {
            let file = scratch.path().join(path);
            fs::create_dir_all(file.parent().expect("a folder")).expect("a folder");
            fs::write(&file, text.as_str().unwrap_or_default().replace("$CHECKOUT", &written))
                .expect("written");
        }
        let mut environment = environment();
        if input["xdg"].as_bool() == Some(true) {
            environment.insert(
                "XDG_CONFIG_HOME".into(),
                scratch.path().join("xdg").to_string_lossy().into_owned(),
            );
        }
        let found =
            mcp_config::discover(Some(&checkout), &scratch.path().join("home"), &environment);
        json!(found.iter().map(|it| server(it, &checkout_path)).collect::<Vec<_>>())
    });
}

fn plain(value: &Json) -> Value {
    match value {
        Json::String(text) => json!(text),
        Json::Array(items) => items.iter().map(plain).collect(),
        Json::Object(entries) => entries
            .iter()
            .map(|(key, value)| (key.clone(), plain(value)))
            .collect::<serde_json::Map<_, _>>()
            .into(),
        other => json!(other.field_text()),
    }
}

#[test]
fn the_pieces() {
    let environment = environment();
    load("api", "mcp-pieces").check(|input| {
        if let Some(text) = input["expandDollar"].as_str() {
            return json!(mcp_config::expand_dollar(text, &environment));
        }
        if let Some(text) = input["expand"].as_str() {
            return json!(mcp_config::expand(text, &environment));
        }
        if let Some(text) = input["keyPath"].as_str() {
            return json!(toml::key_path(text));
        }
        toml::pair(text(input, "pair"))
            .map_or(Value::Null, |(key, value)| json!([key, plain(&value)]))
    });
}

#[test]
fn servers_added_here() {
    let scratch = tempfile::tempdir().expect("a folder");
    let file = scratch.path().join("mcp-servers.json");
    let memory = Arc::new(MemorySecrets::new());
    let added = AddedServers { file: file.clone(), secrets: memory.clone() };
    let map = |pairs: &[(&str, &str)]| {
        pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
    };
    let servers = vec![
        ServerConfig {
            name: "tools".into(),
            source: Source::Overterm,
            transport: Transport::Stdio {
                command: "/usr/bin/tool".into(),
                args: vec!["--x".into(), "a/b".into()],
                env: map(&[("TOKEN", "s3"), ("EMPTY", "")]),
            },
            directory: None,
        },
        ServerConfig {
            name: "remote".into(),
            source: Source::Overterm,
            transport: Transport::Http {
                url: "https://mcp.test/v1".into(),
                headers: map(&[("Authorization", "Bearer h")]),
            },
            directory: None,
        },
        ServerConfig {
            name: "stream".into(),
            source: Source::Overterm,
            transport: Transport::Sse {
                url: "http://localhost/sse".into(),
                headers: BTreeMap::new(),
            },
            directory: None,
        },
        ServerConfig {
            name: "theirs".into(),
            source: Source::ClaudeUser,
            transport: Transport::Http { url: "x".into(), headers: map(&[("H", "never")]) },
            directory: None,
        },
    ];
    let secrets_now = || -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        for (server, name) in [
            ("overterm:tools", "TOKEN"),
            ("overterm:tools", "EMPTY"),
            ("overterm:remote", "Authorization"),
            ("claudeUser:theirs", "H"),
        ] {
            let key = SecretName::new(mcp_config::SECRETS_SERVICE, format!("{server}|{name}"));
            if let Ok(Some(secret)) = memory.read(&key) {
                out.insert(
                    format!("{server}|{name}"),
                    secret.expose_text().unwrap_or_default().to_owned(),
                );
            }
        }
        out
    };
    let step = |added: &AddedServers| {
        json!({
            "file": fs::read_to_string(&file).expect("the file"), "secrets": secrets_now(),
            "loaded": added.load().iter().map(|it| server(it, "/")).collect::<Vec<_>>(),
        })
    };
    added.save(&servers).expect("saved");
    let saved = step(&added);
    added.remove(&servers[0]).expect("removed");
    let removed = step(&added);
    load("api", "mcp-added").check(|input| match input["step"].as_str() {
        Some("save") => saved.clone(),
        Some(_) => removed.clone(),
        None => {
            fs::write(&file, text(input, "stored")).expect("written");
            json!(added.load().iter().map(|it| server(it, "/")).collect::<Vec<_>>())
        }
    });
}

#[test]
fn added_servers_that_cant_be_read_are_kept_beside_the_new_ones() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("MCPServers.json");
    let broken = r#"[{"name": "mine", "kind": "http", "url": 7}]"#;
    fs::write(&file, broken).unwrap();
    let added = AddedServers { file: file.clone(), secrets: Arc::new(MemorySecrets::new()) };
    assert!(added.load().is_empty());
    assert_eq!(fs::read_to_string(&file).unwrap(), broken, "only looked at");
    let server = ServerConfig {
        name: "new".into(),
        source: Source::Overterm,
        transport: Transport::Http { url: "http://mcp.test".into(), headers: BTreeMap::new() },
        directory: None,
    };
    for _ in 0..2 {
        added.save(std::slice::from_ref(&server)).unwrap();
        assert_eq!(added.load().len(), 1);
        let names = fs::read_dir(folder.path()).unwrap().map(|it| it.unwrap().path());
        let aside: Vec<_> = names.filter(|it| *it != file).collect();
        assert_eq!(aside.len(), 1, "{aside:?}");
        assert_eq!(fs::read_to_string(&aside[0]).unwrap(), broken);
    }
}
