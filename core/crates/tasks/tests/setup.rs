//! What a new task begins with.

use std::fs;
use std::path::{Path, PathBuf};

use overterm_activity::agent::Agent;
use overterm_tasks::copy::{Report, copy, problem};
use overterm_tasks::ports::{Blocks, Ports, RANGE, free, is_variable};
use overterm_tasks::presets::{Offered, Preset, Presets, arguments_line, filled};
use overterm_tasks::setup::{Setup, Setups, paths, run_title};
use serde_json::{Value, json};
use tempfile::TempDir;

fn text(text: &str) -> String {
    text.to_owned()
}

fn on(size: u16, variables: &[&str]) -> Ports {
    Ports { is_on: true, size, variables: variables.iter().copied().map(text).collect() }
}

#[test]
fn what_is_typed_is_read_as_it_is_meant() {
    let typed = " .env, .env.local\nconfig/dev.json,, .env \r\n";
    assert_eq!(paths(typed), [".env", ".env.local", "config/dev.json"]);
    let typed = "API_PORT, PORT DB_PORT\nAPI_PORT";
    assert_eq!(Ports::variables(typed), ["API_PORT", "DB_PORT"]);
    assert_eq!(
        arguments_line(" --model opus \n\n--verbose\u{2028}-c"),
        "--model opus --verbose -c"
    );
    assert_eq!(run_title("  npm run dev "), "Run “npm run dev”");
    let title = run_title("docker compose run --rm api npm run dev:everything");
    assert_eq!(title, "Run “docker compose run --rm api npm run dev…”");
    assert_eq!(run_title(&"x".repeat(40)).chars().count(), 46);
    // Only the two places, and nothing in what they bring.
    let asked = "{{branch}} on {{base}}: {{{branch}}} {{other}} {{ {";
    assert_eq!(filled(asked, "{{base}}", "main"), "{{base}} on main: {{{base}}} {{other}} {{ {");
}

#[test]
fn a_command_is_one_line_and_a_block_holds_its_names() {
    let problem = |change: fn(&mut Setup)| {
        let mut setup = Setup::default();
        change(&mut setup);
        setup.problem()
    };
    let line =
        |name: &str| Some(format!("The {name} command is one line; join commands with && or ;."));
    assert_eq!(problem(|it| it.command = text("a\nb")), line("setup"));
    assert_eq!(problem(|it| it.run = text("a\u{2028}b")), line("run"));
    assert_eq!(problem(|it| it.archive = text("a\rb")), line("archive"));
    assert_eq!(problem(|it| it.command = text("a && b; c")), None);
    let size = "A port block holds 2 to 100 ports.";
    assert_eq!(problem(|it| it.ports = on(1, &[])).as_deref(), Some(size));
    assert_eq!(problem(|it| it.ports = on(101, &[])).as_deref(), Some(size));
    assert_eq!(problem(|it| it.ports = Ports { size: 1, ..Ports::default() }), None, "it is off");
    let named = problem(|it| it.ports = on(2, &["API", "1DB"]));
    assert_eq!(named.as_deref(), Some("“1DB” isn’t a variable name a shell takes."));
    let many = problem(|it| it.ports = on(2, &["API", "DB"]));
    assert_eq!(many.as_deref(), Some("3 variables need a block of at least 3 ports."));
    assert_eq!(problem(|it| it.ports = on(3, &["API", "DB"])), None);
    for (name, is_one) in [
        ("API_PORT", true),
        ("_x1", true),
        ("1X", false),
        ("", false),
        ("A-B", false),
        ("ÜB", false),
        ("OVERTERM_X", false),
        ("A B", false),
    ] {
        assert_eq!(is_variable(name), is_one, "{name}");
    }
}

/// A repository, a worktree and somewhere else, side by side.
fn folders() -> (TempDir, PathBuf, PathBuf) {
    let folder = tempfile::tempdir().unwrap();
    let (repository, worktree) = (folder.path().join("shop"), folder.path().join("shop-wt"));
    for one in [&repository, &worktree, &folder.path().join("elsewhere")] {
        fs::create_dir(one).unwrap();
    }
    (folder, repository, worktree)
}

fn write(folder: &Path, name: &str, text: &str) {
    let path = folder.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn copied(paths: &[&str], from: &Path, to: &Path) -> (Vec<String>, Vec<(String, String)>) {
    let paths: Vec<String> = paths.iter().copied().map(text).collect();
    let Report { copied, skipped } = copy(&paths, from, to);
    (copied, skipped)
}

#[test]
fn files_that_git_doesnt_have_are_copied() {
    let (_folder, repository, worktree) = folders();
    write(&repository, ".env", "KEY=1\n");
    write(&repository, "config/dev.json", "{}");
    write(&repository, "fixtures/a/one.txt", "a");
    fs::create_dir(repository.join("fixtures/empty")).unwrap();
    write(&worktree, "there.txt", "the worktree's");
    write(&repository, "there.txt", "the repository's");
    let names = [".env", "config/dev.json", "fixtures", ".env.local", "there.txt"];
    let (done, skipped) = copied(&names, &repository, &worktree);
    assert_eq!(done, [".env", "config/dev.json", "fixtures"]);
    let not = [
        (".env.local", "it isn't in the repository"),
        ("there.txt", "the worktree already has it"),
    ];
    assert_eq!(skipped, not.map(|(name, why)| (text(name), text(why))));
    let read = |name: &str| fs::read_to_string(worktree.join(name)).unwrap();
    assert_eq!((read(".env"), read("fixtures/a/one.txt")), (text("KEY=1\n"), text("a")));
    assert_eq!(read("there.txt"), "the worktree's");
    assert!(worktree.join("fixtures/empty").is_dir());
    let nowhere = repository.join("nowhere");
    let (_, skipped) = copied(&[".env"], &nowhere, &worktree);
    assert_eq!(skipped[0].1, "the repository or the worktree can't be read");
}

#[test]
fn no_path_leads_out() {
    for path in ["../x", "/etc/hosts", "~/.ssh/config", "a/../../x", "", ".", "a/./b", "./a"] {
        assert_eq!(problem(path), Some("it isn't a path inside the repository"), "{path}");
    }
    for path in [".git/config", ".GIT/config", ".git"] {
        assert_eq!(problem(path), Some("git's own folder isn't copied"), "{path}");
    }
    #[cfg(windows)]
    for path in [r"C:\x", r"\x", r"..\x", "C:x"] {
        assert!(problem(path).is_some(), "{path}");
    }
    for path in [".env", "a/b", ".github/x", "a/.git-keep", "a~"] {
        assert_eq!(problem(path), None, "{path}");
    }
}

#[cfg(unix)]
#[test]
fn no_link_leads_out() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let (folder, repository, worktree) = folders();
    let elsewhere = folder.path().join("elsewhere");
    write(&elsewhere, "credentials", "secret");
    symlink(elsewhere.join("credentials"), repository.join(".env")).unwrap();
    write(&repository, "real.txt", "real");
    symlink("real.txt", repository.join("link.txt")).unwrap();
    symlink("nowhere", repository.join("fixtures")).unwrap();
    symlink(".", repository.join("itself")).unwrap();
    let names = [".env", "link.txt", "fixtures", "itself"];
    let (done, skipped) = copied(&names, &repository, &worktree);
    assert_eq!(done, ["link.txt"]);
    let why: Vec<&str> = skipped.iter().map(|it| it.1.as_str()).collect();
    let outside = "it leads outside the repository";
    assert_eq!(why, [outside, "it isn't in the repository", outside]);
    assert!(worktree.join("link.txt").symlink_metadata().unwrap().is_file(), "what it leads to");

    // A folder of the worktree's that leads elsewhere, or nowhere.
    write(&repository, "config/new/dev.json", "{}");
    symlink(&elsewhere, worktree.join("config")).unwrap();
    let place = "its place in the worktree leads outside it";
    let (_, skipped) = copied(&["config/new/dev.json"], &repository, &worktree);
    assert_eq!(skipped[0].1, place);
    assert!(!elsewhere.join("new").exists(), "nothing is made there");
    fs::remove_file(worktree.join("config")).unwrap();
    symlink(folder.path().join("nowhere"), worktree.join("config")).unwrap();
    let (_, skipped) = copied(&["config/new/dev.json"], &repository, &worktree);
    assert_eq!(skipped[0].1, place);
    assert!(!folder.path().join("nowhere").exists());

    // A link that leads nowhere is there, all the same.
    symlink("nowhere", worktree.join("real.txt")).unwrap();
    let (_, skipped) = copied(&["real.txt"], &repository, &worktree);
    assert_eq!(skipped[0].1, "the worktree already has it");

    // In a folder, a link is one, and a script stays one.
    write(&repository, "kit/run", "#!/bin/sh\n");
    fs::set_permissions(repository.join("kit"), fs::Permissions::from_mode(0o700)).unwrap();
    fs::set_permissions(repository.join("kit/run"), fs::Permissions::from_mode(0o755)).unwrap();
    symlink("run", repository.join("kit/also")).unwrap();
    assert_eq!(copied(&["kit"], &repository, &worktree).0, ["kit"]);
    assert_eq!(fs::read_link(worktree.join("kit/also")).unwrap(), Path::new("run"));
    let mode = |name: &str| fs::metadata(worktree.join(name)).unwrap().permissions().mode() & 0o777;
    assert_eq!((mode("kit/run"), mode("kit")), (0o755, 0o700));
}

#[test]
fn a_block_is_free_in_every_sense() {
    let none = |_: u16| false;
    assert_eq!(free(10, &[], 100..=199, none), Some(100..=109));
    assert_eq!(free(10, &[100..=109, 115..=120], 100..=199, none), Some(121..=130));
    assert_eq!(free(5, &[115..=120, 100..=109], 100..=199, none), Some(110..=114), "a gap");
    assert_eq!(free(10, &[], 100..=199, |port| port == 103 || port == 117), Some(104..=113));
    assert_eq!(free(10, &[], 100..=109, |port| port == 109), None);
    let taken = |last: u16| std::slice::from_ref(&(100..=last)).to_vec();
    assert_eq!(free(10, &taken(104), 100..=114, none), Some(105..=114));
    assert_eq!(free(10, &taken(105), 100..=114, none), None);
    assert_eq!(free(0, &[], 100..=109, none), None);
    assert_eq!(free(10, &[], 65530..=65535, none), None);
}

#[test]
fn each_worktree_has_its_block() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("task-ports.json");
    let mut blocks = Blocks::open(&file);
    let (a, b, shop) = (Path::new("/r/shop-a"), Path::new("/r/shop-b"), Path::new("/r/shop"));
    let ports = on(5, &["API_PORT", "DB_PORT"]);
    let none = |_: u16| false;
    let first = *RANGE.start();
    let busy = |port: u16| port == first + 7;
    let one = blocks.reserve(a, shop, "feat/a", &ports, none).unwrap().unwrap().clone();
    assert_eq!(one.ports, first..=first + 4);
    let two = blocks.reserve(b, shop, "feat/b", &ports, busy).unwrap().unwrap().clone();
    assert_eq!(two.ports, first + 8..=first + 12);
    let again = blocks.reserve(a, shop, "renamed", &on(9, &[]), none).unwrap().unwrap();
    assert_eq!(*again, one, "it keeps the one that it has");
    let off = blocks.reserve(shop, shop, "main", &Ports::default(), none).unwrap();
    assert_eq!(off, None);
    let wrong = blocks.reserve(shop, shop, "main", &on(1, &[]), none).unwrap();
    assert_eq!(wrong, None);

    let given = one.environment();
    let given: Vec<(&str, String)> =
        given.iter().map(|(name, value)| (name.as_str(), value.clone())).collect();
    let expected = [
        ("PORT", first.to_string()),
        ("OVERTERM_PORT_RANGE", format!("{first}-{}", first + 4)),
        ("API_PORT", (first + 1).to_string()),
        ("DB_PORT", (first + 2).to_string()),
    ];
    assert_eq!(given, expected);
    let named = [first, first + 2, first + 3, first + 5].map(|port| one.variable(port));
    assert_eq!(named, [Some("PORT"), Some("DB_PORT"), None, None]);

    let said =
        format!("{}: PORT {first}, API_PORT {}, DB_PORT {}", one.span(), first + 1, first + 2);
    assert_eq!(one.said(), said);

    let mut blocks = Blocks::open(&file);
    assert_eq!(blocks.all(), [one.clone(), two.clone()]);
    assert_eq!(blocks.around(&a.join("src")), Some(&one));
    assert_eq!(blocks.around(Path::new("/r/shop-ab")), None);
    let said =
        format!("Port blocks reserved by New Task: {} feat/a, {} feat/b.", one.span(), two.span());
    assert_eq!(blocks.summary(), Some(said));
    blocks.release(a).unwrap();
    blocks.forget_deleted(|_| false).unwrap();
    assert_eq!(Blocks::open(&file).all(), std::slice::from_ref(&two));
    // The lowest first, whichever came last.
    blocks.reserve(shop, shop, "main", &ports, none).unwrap();
    let said = blocks.summary().unwrap();
    assert!(said.ends_with(&format!("{} main, {} feat/b.", one.span(), two.span())), "{said}");
    blocks.release(shop).unwrap();
    blocks.forget_deleted(|path| path == b).unwrap();
    assert_eq!((blocks.summary(), Blocks::open(&file).all().len()), (None, 0));
}

fn kept(name: &str, text: &Value) -> (TempDir, PathBuf) {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join(name);
    fs::write(&file, text.to_string()).unwrap();
    (folder, file)
}

fn read(file: &Path) -> Value {
    serde_json::from_slice(&fs::read(file).unwrap()).unwrap()
}

#[test]
fn a_repositorys_setup_is_kept() {
    let old = json!({
        "/r/shop": {"copy": [".env"], "command": "npm ci", "colour": "red"},
        "/r/new": {"wait": 3},
    });
    let (_folder, file) = kept("task-setups.json", &old);
    let mut setups = Setups::open(&file);
    let (shop, blog) = (Path::new("/r/shop"), Path::new("/r/blog"));
    let mut setup = setups.of(shop);
    let expected = Setup { copy: vec![text(".env")], command: text("npm ci"), ..Setup::default() };
    assert_eq!(setup, expected, "of a version that knew no more");
    assert!(setups.of(blog).is_empty());
    setup.run = text("npm run dev");
    setup.archive = text("docker compose down");
    setup.ports = on(20, &["API"]);
    setups.set(shop, &setup).unwrap();
    setups.set(blog, &setup).unwrap();
    let mut setups = Setups::open(&file);
    assert_eq!((setups.of(shop), setups.of(blog)), (setup.clone(), setup));
    assert_eq!(read(&file)["/r/shop"]["colour"], "red", "a newer version's");
    setups.set(blog, &Setup::default()).unwrap();
    setups.set(shop, &Setup::default()).unwrap();
    let now = read(&file);
    assert_eq!(now.get("/r/blog"), None);
    assert_eq!(
        (&now["/r/shop"]["colour"], &now["/r/shop"]["command"]),
        (&json!("red"), &json!(""))
    );
    assert_eq!(now["/r/new"], old["/r/new"]);
}

/// Of one that the shipped app wrote nothing is lost that has no field here, and what
/// isn't done is said.
#[test]
fn a_preset_keeps_what_isnt_here_yet() {
    let old = json!({"/r/shop": [{
        "name": "All", "agent": "claude", "base": "main", "layout": "wide", "startStack": true,
        "kubeContext": "dev", "isolation": "jail", "colour": "red",
    }]});
    let (_folder, file) = kept("task-presets.json", &old);
    let mut presets = Presets::open(&file);
    let shop = Path::new("/r/shop");
    let all = presets.of(shop).remove(0);
    let notes = all.not_here();
    let says = |word: &str| notes.iter().filter(|it| it.contains(word)).count();
    assert_eq!(["jail", "dev", "compose", "wide"].map(says), [1, 0, 1, 1], "{notes:?}");
    let mut fields = Preset::new("All");
    (fields.agent, fields.base) = (Some(Agent::Codex), text("next"));
    presets.save(shop, &fields.clone().over(&all)).unwrap();
    let mut expected = old["/r/shop"][0].clone();
    (expected["agent"], expected["base"]) = (json!("codex"), json!("next"));
    for (name, empty) in [("arguments", ""), ("setupCommand", ""), ("task", "")] {
        expected[name] = json!(empty);
    }
    expected["copy"] = json!([]);
    assert_eq!(read(&file)["/r/shop"][0], expected);
    fields.is_isolated = Some(true);
    presets.save(shop, &fields.clone().over(&all)).unwrap();
    assert_eq!(read(&file)["/r/shop"][0]["isolation"], "sandbox");
    assert_eq!(Presets::open(&file).of(shop)[0].is_isolated, Some(true));
    for (network, word) in [("", "container"), ("allowed", "container:allowed")] {
        fields.is_isolated = None;
        fields.container = Some(text(network));
        presets.save(shop, &fields.clone().over(&all)).unwrap();
        assert_eq!(read(&file)["/r/shop"][0]["isolation"], word);
        let kept = Presets::open(&file).of(shop).remove(0);
        assert_eq!((kept.container.as_deref(), kept.is_isolated), (Some(network), None));
        assert!(kept.not_here().iter().all(|it| !it.contains("isolates")));
    }
}

#[test]
fn a_preset_is_kept_under_its_name() {
    let old = json!({"/r/shop": [
        {"name": "Old", "agent": "aider", "layout": null, "colour": "red"},
        {"title": "no name"},
    ]});
    let (_folder, file) = kept("task-presets.json", &old);
    let mut presets = Presets::open(&file);
    let shop = Path::new("/r/shop");
    let mut fix = Preset::new("  Bug fix ");
    fix.agent = Some(Agent::Claude);
    fix.arguments = text("--model opus");
    fix.copy = vec![text(".env")];
    fix.kube_context = Some(text("dev"));
    presets.save(shop, &fix).unwrap();
    presets.save(Path::new("/r/blog"), &fix).unwrap();
    fix.base = text("main");
    presets.save(shop, &fix).unwrap();
    let names = |presets: &Presets| -> Vec<String> {
        presets.of(shop).into_iter().map(|it| it.name).collect()
    };
    let mut presets = Presets::open(&file);
    assert_eq!(names(&presets), ["Old", "Bug fix"]);
    let found = presets.of(shop).remove(1);
    assert_eq!((found.base.as_str(), found.agent), ("main", Some(Agent::Claude)));
    assert_eq!((&found.kube_context, &found.layout), (&fix.kube_context, &None));
    assert_eq!(read(&file)["/r/shop"][1], old["/r/shop"][1], "what can't be read stays");

    // Another agent than this version knows is a shell here, and stays what it is.
    let mut unknown = presets.of(shop).remove(0);
    assert_eq!(unknown.agent, None);
    unknown.base = text("dev");
    presets.save(shop, &unknown).unwrap();
    let saved = read(&file)["/r/shop"][2].clone();
    assert_eq!((&saved["agent"], &saved["colour"]), (&json!("aider"), &json!("red")));
    unknown.agent = Some(Agent::Pi);
    presets.save(shop, &unknown).unwrap();
    assert_eq!(read(&file)["/r/shop"][2]["agent"], "pi");

    for name in ["", " \n ", "a\nb", &"x".repeat(61)] {
        assert!(presets.save(shop, &Preset::new(name)).is_err(), "{name}");
    }
    presets.remove(shop, "Old").unwrap();
    presets.remove(Path::new("/r/blog"), "Bug fix").unwrap();
    assert_eq!(names(&presets), ["Bug fix"]);
    assert_eq!(read(&file).as_object().unwrap().len(), 1);
}

#[test]
fn a_preset_takes_what_there_is_here() {
    let mut preset = Preset::new("Spike");
    assert_eq!(preset.summary(), "Shell only");
    preset.agent = Some(Agent::Codex);
    preset.command = text("npm ci");
    preset.starts_stack = true;
    preset.kube_context = Some(text("dev"));
    preset.layout = Some(text("wide"));
    assert_eq!(preset.summary(), "Codex · runs npm ci · compose · ⎈ dev · wide");
    let (contexts, layouts) = ([text("dev")], [text("wide")]);
    let all = Offered {
        base: "main",
        has_compose_file: true,
        contexts: Some(&contexts),
        layouts: &layouts,
    };
    let (it, notes) = preset.on(all);
    let mut expected = preset.clone();
    expected.base = text("main");
    assert_eq!((it, notes), (expected, vec![]));

    let (it, notes) =
        preset.on(Offered { base: "main", contexts: Some(&[]), ..Offered::default() });
    assert_eq!((it.starts_stack, it.kube_context, it.layout), (false, None, None));
    assert_eq!(
        notes,
        [
            "Its Kubernetes context “dev” isn’t offered here: your current context is used.",
            "Its layout “wide” is no longer saved.",
            "It starts a compose stack, and this repository has no compose file.",
        ]
    );
    // They aren't read yet: nothing is said, and none is taken.
    let (it, notes) = preset.on(Offered { contexts: None, ..all });
    assert_eq!((it.kube_context, notes.len()), (None, 0));
    preset.base = text("dev");
    assert_eq!(preset.on(all).0.base, "dev");
}

/// Whichever file it is, it isn't written over when it can't be read.
#[test]
fn a_garbled_file_is_laid_aside() {
    type Change = fn(&Path) -> std::io::Result<()>;

    let stores: [(&str, Change); 3] = [
        ("setups.json", |file| {
            let setup = Setup { command: "x".to_owned(), ..Setup::default() };
            Setups::open(file).set(Path::new("/r/shop"), &setup)
        }),
        ("presets.json", |file| Presets::open(file).save(Path::new("/r/shop"), &Preset::new("x"))),
        ("ports.json", |file| {
            let mut blocks = Blocks::open(file);
            assert!(blocks.note().unwrap().contains("port blocks in it aren't shown"));
            let (shop, ports) = (Path::new("/r/shop"), Ports { is_on: true, ..Ports::default() });
            blocks.reserve(shop, shop, "x", &ports, |_| false).map(drop)
        }),
    ];
    for (name, change) in stores {
        for garbled in ["{", "7"] {
            let folder = tempfile::tempdir().unwrap();
            let file = folder.path().join(name);
            fs::write(&file, garbled).unwrap();
            change(&file).unwrap();
            let others = fs::read_dir(folder.path()).unwrap().map(|it| it.unwrap().path());
            let aside = others.into_iter().find(|it| *it != file).unwrap();
            assert_eq!(fs::read_to_string(aside).unwrap(), garbled, "{name}");
            assert!(file.exists());
        }
    }
}
