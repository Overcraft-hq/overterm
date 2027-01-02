//! Real servers, those of them that are installed here:
//! `OVERTERM_LSP_TESTS=1 cargo test -p overterm-lsp --test real -- --nocapture`.
//!
//! Nothing is downloaded. Their projects, caches and home folder are
//! temporary ones, and Go may not use the network.

mod support;

use std::collections::BTreeSet;
use std::env;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use overterm_lsp::{Encoding, Servers, Status};
use overterm_platform::process::warden::Guard;
use overterm_platform::process::{Environment, Processes};
use overterm_platform::{App, Platform};
use overterm_text::{Buffer, Change, Rope};
use serde_json::json;
use support::{Editor, until};

struct Project {
    folder: tempfile::TempDir,
    servers: Servers,
    processes: Processes,
    _platform: Platform,
}

impl Project {
    fn new(files: &[(&str, &str)]) -> Option<Self> {
        env::var_os("OVERTERM_LSP_TESTS")?;
        let folder = tempfile::tempdir().unwrap();
        for (name, text) in files {
            let path = folder.path().join("repo").join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        std::fs::create_dir_all(folder.path().join("repo/.git")).unwrap();
        std::fs::create_dir_all(folder.path().join("home")).unwrap();
        let platform = Platform::isolated(App::OVERTERM).unwrap();
        let processes = Processes::new(Guard::Nobody).unwrap();
        let environment = environment(&folder.path().join("home"));
        let servers = Servers::new(&platform, processes.clone(), environment).with_installed();
        Some(Self { folder, servers, processes, _platform: platform })
    }

    /// By its real path: macOS's temporary folder is behind a link.
    fn path(&self, name: &str) -> PathBuf {
        self.folder.path().canonicalize().unwrap().join("repo").join(name)
    }

    /// Nothing where its server isn't here.
    fn open(&self, name: &str) -> Option<Editor> {
        let path = self.path(name);
        let text = std::fs::read_to_string(&path).unwrap();
        let buffer = Buffer::new(Rope::from_str(&text));
        let server = self.servers.open(&path, buffer.text(), || {}).unwrap();
        let begun = Instant::now();
        while !matches!(server.status(), Status::Running | Status::Missing) {
            let status = server.status();
            assert!(!matches!(status, Status::Failed(_)), "{status:?} {:#?}", server.log());
            assert!(begun.elapsed() < Duration::from_secs(60), "{status:?} {:#?}", server.log());
            std::thread::sleep(Duration::from_millis(5));
        }
        let name = server.server_name();
        eprintln!("{path:?}: {name:?} {:?} in {:?}", server.status(), begun.elapsed());
        (server.status() == Status::Running).then_some(Editor { buffer, server })
    }

    fn end(&self) {
        let begun = Instant::now();
        self.servers.shutdown();
        eprintln!("ended in {:?}", begun.elapsed());
        until("gone", || self.processes.running().is_empty());
    }
}

/// Also of a test that fails: nobody guards its programs.
impl Drop for Project {
    fn drop(&mut self) {
        self.processes.shutdown(Duration::from_secs(1));
    }
}

/// The person's `PATH`, and nothing else of theirs.
fn environment(home: &std::path::Path) -> Environment {
    let mut folders: Vec<PathBuf> =
        env::split_paths(&env::var_os("PATH").unwrap_or_default()).collect();
    if let Some(theirs) = env::home_dir() {
        folders.extend(["go/bin", ".cargo/bin"].map(|below| theirs.join(below)));
    }
    Environment::empty()
        .with("PATH", env::join_paths(folders).unwrap())
        .with("HOME", home)
        .with("TMPDIR", home)
        .with("LANG", "en_US.UTF-8")
        .with("GOPATH", home.join("go"))
        .with("GOCACHE", home.join("go-build"))
        .with("GOFLAGS", "-mod=mod")
        .with("GOPROXY", "off")
        .with("GOTOOLCHAIN", "local")
        .with("GOTELEMETRY", "off")
}

fn at(editor: &Editor, text: &str) -> usize {
    editor.text().find(text).unwrap_or_else(|| panic!("no {text:?} in {}", editor.text()))
}

fn put_at(editor: &mut Editor, place: &str, text: &str) {
    let at = at(editor, place);
    editor.put(at, text);
}

fn is_clean(editor: &Editor) -> bool {
    editor.server.diagnostics().is_empty()
}

const GO: &[(&str, &str)] = &[
    ("go.mod", "module example.com/acme\n\ngo 1.21\n"),
    (
        "main.go",
        "package main\n\nimport \"fmt\"\n\n// 🎉 é\nfunc main() {\n\tfmt.Println(\"🎉\", \
         greeting(\"é\"))\n}\n",
    ),
    (
        "greeting.go",
        "package main\n\n// greeting says hello.\nfunc greeting(name string) string {\n\treturn \
         \"hello \" + name\n}\n",
    ),
];

#[test]
fn gopls() {
    let Some(project) = Project::new(GO) else { return };
    let Some(mut main) = project.open("main.go") else { return };
    let begun = Instant::now();
    let hover = main.server.hover(at(&main, "greeting(")).wait().unwrap().unwrap();
    assert!(hover.markdown.contains("greeting says hello"), "{hover:?}");
    eprintln!("first hover in {:?}", begun.elapsed());
    assert!(is_clean(&main));

    // After letters of four and two bytes, so its columns have to be right.
    put_at(&mut main, "greeting(", "un");
    until("undefined", || main.bad() == ["ungreeting"]);
    main.edit(vec![{
        let start = at(&main, "ungreeting");
        Change::new(start..start + 2, "")
    }]);
    until("clean", || is_clean(&main));

    let definitions = main.server.definitions(at(&main, "greeting(")).wait().unwrap();
    assert!(definitions[0].path.ends_with("greeting.go"));
    eprintln!("counts {:?}", definitions[0].encoding);
    let greeting = Rope::from_str(GO[2].1);
    assert_eq!(greeting.slice(definitions[0].bytes(&greeting)).to_string(), "greeting");
    assert_eq!(main.server.references(at(&main, "greeting("), true).wait().unwrap().len(), 2);

    let end = at(&main, "\n}\n");
    main.put(end, "\n\tfmt.");
    let dot = at(&main, "fmt.\n") + 4;
    let completions = main.server.completions(dot, Some('.')).wait().unwrap();
    let sprint = completions.items.iter().find(|item| item.label == "Sprintf").unwrap();
    assert!(sprint.detail.as_deref().unwrap_or_default().starts_with("func"));
    main.put(dot, "Sprintf(");
    let help = main.server.signatures(dot + 8, Some('('), false).wait().unwrap().unwrap();
    assert!(help.current().unwrap().label.starts_with("Sprintf"));
    let undone = main.buffer.undo().unwrap();
    main.server.changed(&undone.splices, main.buffer.text());
    let undone = main.buffer.undo().unwrap();
    main.server.changed(&undone.splices, main.buffer.text());

    let edit = main.server.rename(at(&main, "greeting("), "welcome").wait().unwrap();
    let names: BTreeSet<_> =
        edit.files.iter().map(|file| file.path.file_name().unwrap().to_owned()).collect();
    assert_eq!(names, BTreeSet::from(["greeting.go".into(), "main.go".into()]));
    for file in &edit.files {
        if file.is_open() {
            let changes = file.changes(main.buffer.text()).unwrap();
            main.edit(changes);
        } else {
            let mut other = Buffer::new(greeting.clone());
            let changes = file.changes(other.text()).unwrap();
            let edit = overterm_text::Edit { changes, selections: vec![] };
            other.edit(edit, overterm_text::Kind::Command, &[]).unwrap();
            // It is told of the file by the watcher alone.
            std::fs::write(&file.path, other.text().to_string()).unwrap();
        }
    }
    assert!(main.text().contains("welcome(\"é\")"));
    let place = at(&main, "welcome(");
    until("the other file's change", || {
        let hover = main.server.hover(place).wait().unwrap();
        hover.is_some_and(|hover| hover.markdown.contains("func welcome"))
    });

    put_at(&mut main, "func main", "  var x   = 1\n");
    let changes = main.server.formatting(4, false).wait().unwrap();
    main.edit(changes);
    assert!(main.text().contains("\nvar x = 1\n"), "{}", main.text());
    let symbols = main.server.symbols().wait().unwrap();
    let names: Vec<_> = symbols.iter().map(|symbol| symbol.name.as_str()).collect();
    assert_eq!(names, ["x", "main"]);
    assert!(!main.server.folds().wait().unwrap().is_empty());
    project.end();
}

#[test]
fn clangd() {
    let files = [
        ("add.h", "/// Adds.\nint add(int a, int b);\n"),
        ("add.cpp", "#include \"add.h\"\nint add(int a, int b) { return a + b; }\n"),
        ("main.cpp", "#include \"add.h\"\nint main() {\n  /* 🎉 */ return add(1, 2);\n}\n"),
    ];
    let Some(project) = Project::new(&files) else { return };
    let command = |name: &str| {
        let folder = project.path("");
        json!({"directory": folder, "file": name, "arguments": ["c++", "-std=c++17", "-c", name]})
    };
    let commands = json!([command("main.cpp"), command("add.cpp")]);
    std::fs::write(project.path("compile_commands.json"), commands.to_string()).unwrap();
    let Some(mut main) = project.open("main.cpp") else { return };
    let hover = main.server.hover(at(&main, "add(")).wait().unwrap().unwrap();
    assert!(hover.markdown.contains("Adds."), "{hover:?}");
    put_at(&mut main, "add(", "un");
    until("undeclared", || main.bad() == ["unadd"]);
    let definitions = main.server.definitions(at(&main, "add.h")).wait().unwrap();
    assert!(definitions[0].path.ends_with("add.h"));
    eprintln!("counts {:?}", definitions[0].encoding);
    assert_eq!(definitions[0].encoding, Encoding::Utf8);
    let start = at(&main, "unadd");
    main.edit(vec![Change::new(start..start + 2, "")]);
    until("clean", || is_clean(&main));
    let place = at(&main, "add(");
    let completions = main.server.completions(place + 2, None).wait().unwrap();
    assert!(completions.items.iter().any(|item| item.text.starts_with("add")));
    // It knows of the other files once it has read them.
    let rename = || main.server.rename(place, "sum").wait().unwrap();
    until("all files", || rename().files.len() == 3);
    let edit = rename();
    let file = edit.files.iter().find(|file| file.is_open()).unwrap();
    let changes = file.changes(main.buffer.text()).unwrap();
    main.edit(changes);
    assert!(main.text().contains("/* 🎉 */ return sum(1, 2);"));
    put_at(&mut main, "return", "    ");
    let changes = main.server.formatting(2, true).wait().unwrap();
    main.edit(changes);
    assert!(main.text().contains("/* 🎉 */ return sum(1, 2);"));
    assert_eq!(main.server.symbols().wait().unwrap()[0].name, "main");
    project.end();
}

#[test]
fn sourcekit_lsp() {
    let text = "/// Says hello.\nfunc greeting(name: String) -> String {\n    return \"🎉\" + \
                name\n}\n\nlet é = greeting(name: \"x\")\nprint(é)\n";
    let Some(project) = Project::new(&[("main.swift", text)]) else { return };
    let Some(mut main) = project.open("main.swift") else { return };
    let begun = Instant::now();
    let hover = main.server.hover(at(&main, "greeting(name: \"x")).wait().unwrap().unwrap();
    assert!(hover.markdown.contains("Says hello"), "{hover:?}");
    eprintln!("first hover in {:?}", begun.elapsed());
    put_at(&mut main, "greeting(name: \"x", "un");
    until("unknown", || main.bad() == ["ungreeting"]);
    let start = at(&main, "ungreeting");
    main.edit(vec![Change::new(start..start + 2, "")]);
    until("clean", || is_clean(&main));
    let definitions = main.server.definitions(at(&main, "greeting(name: \"x")).wait().unwrap();
    eprintln!("counts {:?}", definitions[0].encoding);
    let place = definitions[0].bytes(main.buffer.text());
    assert_eq!(place.start, at(&main, "greeting(name: S"));
    let symbols = main.server.symbols().wait().unwrap();
    assert!(symbols.iter().any(|symbol| symbol.name == "greeting(name:)"), "{symbols:?}");
    let end = main.buffer.text().len();
    main.put(end, "\"\".upper");
    let completions = main.server.completions(end + 8, None).wait().unwrap();
    assert!(completions.items.iter().any(|item| item.label.starts_with("uppercased")));
    project.end();
}

/// rustup has a stand-in for it whether or not it is installed.
#[test]
fn rust_analyzer() {
    let files = [
        ("Cargo.toml", "[package]\nname = \"acme\"\nversion = \"0.1.0\"\nedition = \"2024\"\n"),
        ("src/main.rs", "fn main() {\n    println!(\"🎉\");\n}\n"),
    ];
    let Some(project) = Project::new(&files) else { return };
    let Some(main) = project.open("src/main.rs") else { return };
    assert_eq!(main.server.symbols().wait().unwrap()[0].name, "main");
    project.end();
}
