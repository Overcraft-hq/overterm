//! Real servers in a real pane, those that are installed here:
//! `OVERTERM_LSP_TESTS=1 cargo test -p overterm-editor real -- --ignored
//! --nocapture --test-threads=1`.
//!
//! Each is taken through the same things in a project made for it, and the
//! test says which of them it does and in what time. Nothing is downloaded:
//! no project needs anything, their home folder is a temporary one, and Go is
//! told to stay off the network.

use std::fs;
use std::time::{Duration, Instant};

use gpui::{Entity, TestAppContext, VisualTestContext};
use overterm_lsp::Status;
use serde_json::json;

use super::going::{gone_to, rows};
use super::select;
use super::serving::Bench;
use crate::{Command, EditorPane, Options};

/// A project of two files. The other one has a function of two arguments, which
/// is called in the one that is open, after letters of more than one byte.
struct Case {
    project: &'static [(&'static str, &'static str)],
    other: (&'static str, &'static str),
    open: (&'static str, &'static str),
    /// The function, and words of its comment.
    function: &'static str,
    about: &'static str,
    /// Its second argument, as it is marked in what a call takes.
    second: &'static str,
    /// What a call is typed with after its name, up to the second argument.
    first: &'static str,
    /// Something that is defined in the open file.
    symbol: &'static str,
    /// The file it is defined in.
    defined: &'static str,
    /// The places the function is at, and those it has when it is renamed.
    references: usize,
    renamed: &'static str,
    /// What isn't expected of this server.
    lacks: &'static [&'static str],
    /// What the line of the call begins with, and what ends it before the call:
    /// `/* ` and `*/ ` where the language has such comments.
    marks: [&'static str; 2],
}

const COMMENT: [&str; 2] = ["/* ", "*/ "];

type Pane = Entity<EditorPane>;

/// Whether it is so at last.
fn comes(
    cx: &mut VisualTestContext,
    mut is_so: impl FnMut(&mut VisualTestContext) -> bool,
) -> bool {
    let begun = Instant::now();
    while begun.elapsed() < Duration::from_secs(45) {
        cx.run_until_parked();
        if is_so(cx) {
            return true;
        }
        // What waits for the hand to rest goes by the test's clock.
        cx.executor().advance_clock(Duration::from_millis(5));
        std::thread::sleep(Duration::from_millis(5));
    }
    false
}

fn press(command: &str, cx: &mut VisualTestContext) {
    let command = Command::named(command).unwrap();
    cx.simulate_keystrokes(command.ours()[0]);
}

fn text(pane: &Pane, cx: &mut VisualTestContext) -> String {
    pane.read_with(cx, |pane, _| pane.text().to_string())
}

fn go(pane: &Pane, words: &str, cx: &mut VisualTestContext) {
    let at = text(pane, cx).find(words).unwrap_or_else(|| panic!("no {words}"));
    select(pane, &[at..at], cx);
}

fn status(pane: &Pane, cx: &mut VisualTestContext) -> Option<Status> {
    pane.read_with(cx, |pane, _| pane.server_status())
}

fn hovered(pane: &Pane, cx: &mut VisualTestContext) -> String {
    pane.read_with(cx, |pane, _| pane.hovered()).unwrap_or_default()
}

fn has_no_problem(pane: &Pane, cx: &mut VisualTestContext) -> bool {
    pane.read_with(cx, |pane, _| pane.problem_count().is_none())
}

/// As it was opened.
fn all_back(pane: &Pane, cx: &mut VisualTestContext) {
    cx.simulate_keystrokes("escape");
    super::take_all_back(pane, cx, |cx| press("edit.undo", cx));
}

impl Case {
    fn call(&self) -> String {
        format!("{}(", self.function)
    }

    /// Where the function is called.
    fn at_call(&self, pane: &Pane, cx: &mut VisualTestContext) {
        go(pane, &self.call(), cx);
    }

    fn is_told_of_mistakes(&self, pane: &Pane, cx: &mut VisualTestContext) -> bool {
        self.at_call(pane, cx);
        cx.simulate_input("un");
        let wrong = format!("un{}", self.function);
        let is_there = comes(cx, |cx| {
            pane.read_with(cx, |pane, _| {
                let words = |one: &overterm_lsp::Diagnostic| pane.text().slice(one.range.clone());
                pane.service.problems.iter().any(|one| words(one).to_string().contains(&*wrong))
            })
        });
        press("editor.nextProblem", cx);
        let is_said = comes(cx, |cx| hovered(pane, cx).contains(&wrong));
        eprintln!("    {}", hovered(pane, cx).replace('\n', " / "));
        all_back(pane, cx);
        is_there && is_said && comes(cx, |cx| has_no_problem(pane, cx))
    }

    fn says_what_it_is(&self, pane: &Pane, cx: &mut VisualTestContext) -> bool {
        self.at_call(pane, cx);
        let mut asked = Instant::now();
        let is_said = comes(cx, |cx| {
            // A server that has just begun may know nothing of it yet, or say
            // that it is still reading the project (tsserver's `(loading...)`).
            let said = hovered(pane, cx);
            if said.is_empty()
                || !said.contains(self.about) && asked.elapsed() > Duration::from_millis(500)
            {
                cx.simulate_keystrokes("escape");
                press("editor.showHover", cx);
                asked = Instant::now();
            }
            hovered(pane, cx).contains(self.about)
        });
        eprintln!("    {}", hovered(pane, cx).replace('\n', " / "));
        cx.simulate_keystrokes("escape");
        is_said
    }

    /// Puts in the function's name by some of its letters.
    fn completes(&self, pane: &Pane, cx: &mut VisualTestContext) -> bool {
        go(pane, self.marks[1], cx);
        cx.simulate_keystrokes("right right right");
        cx.simulate_input(" ");
        cx.simulate_keystrokes("left");
        cx.simulate_input(&self.function[..3]);
        let listed = |cx: &mut VisualTestContext| {
            pane.update(cx, |pane, cx| {
                pane.completes(cx);
                let list = pane.completing.as_ref();
                list.map(crate::completion::Completing::texts).unwrap_or_default()
            })
        };
        // With what the server says of it, not as a word of the text alone.
        let offered = |cx: &mut VisualTestContext| {
            let known = self.second.trim_matches(['<', '>']);
            listed(cx).first().is_some_and(|row| row.contains(self.function) && row.contains(known))
        };
        let is_offered = comes(cx, offered);
        eprintln!("    {:?}", listed(cx).first());
        cx.simulate_keystrokes("enter");
        let put = format!("{}{}", self.marks[1], self.function);
        is_offered && comes(cx, |cx| text(pane, cx).contains(&put))
    }

    /// Right after the name that was completed.
    fn says_what_it_takes(&self, pane: &Pane, cx: &mut VisualTestContext) -> bool {
        // Some put the brackets in too, or a place for each argument.
        all_back(pane, cx);
        // On a line of its own: right before another call it is that one's to
        // gopls.
        go(pane, self.marks[0], cx);
        cx.simulate_keystrokes("enter up");
        cx.simulate_input(&self.call());
        cx.simulate_input(self.first);
        let signature = |cx: &mut VisualTestContext| pane.read_with(cx, |pane, _| pane.signature());
        let is_said = comes(cx, |cx| signature(cx).is_some_and(|text| text.contains(self.second)));
        eprintln!("    {:?}", signature(cx));
        all_back(pane, cx);
        is_said
    }

    fn goes_to_it(&self, pane: &Pane, cx: &mut VisualTestContext) -> bool {
        let gone = gone_to(pane, cx);
        self.at_call(pane, cx);
        press("editor.goToDefinition", cx);
        comes(cx, |_| {
            let gone = gone.borrow();
            gone.first().is_some_and(|target| target.file().ends_with(self.defined))
        })
    }

    fn lists_its_places(&self, pane: &Pane, cx: &mut VisualTestContext) -> bool {
        // It knows of the other files once it has read them.
        let mut last = None;
        let has_all = comes(cx, |cx| {
            cx.simulate_keystrokes("escape");
            self.at_call(pane, cx);
            press("editor.findReferences", cx);
            let begun = Instant::now();
            while begun.elapsed() < Duration::from_secs(5) {
                last = rows(pane, cx).or(last.take());
                if last.as_ref().is_some_and(|rows| rows.len() == self.references) {
                    return true;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            false
        });
        eprintln!("    {last:?}");
        cx.simulate_keystrokes("escape");
        has_all
    }

    fn lists_the_symbols(&self, pane: &Pane, cx: &mut VisualTestContext) -> bool {
        press("editor.goToSymbol", cx);
        let has = |cx: &mut VisualTestContext| {
            rows(pane, cx).unwrap_or_default().iter().any(|row| row.contains(self.symbol))
        };
        let is_there = comes(cx, has);
        eprintln!("    {:?}", rows(pane, cx));
        cx.simulate_keystrokes("escape");
        is_there
    }

    fn renames_it(&self, bench: &Bench, pane: &Pane, cx: &mut VisualTestContext) -> bool {
        let mut last = None;
        let has_all = comes(cx, |cx| {
            self.at_call(pane, cx);
            press("editor.renameSymbol", cx);
            cx.simulate_input("welcome");
            cx.simulate_keystrokes("enter");
            let is_done = |pane: &EditorPane| pane.renames().is_none() && pane.said.is_some();
            comes(cx, |cx| cx.has_pending_prompt() || pane.read_with(cx, |pane, _| is_done(pane)));
            last = cx.pending_prompt();
            match &last {
                Some((_, about)) if about.starts_with(self.renamed) => return true,
                Some(_) => {
                    cx.simulate_prompt_answer("Cancel");
                }
                // In this file alone it is done without asking.
                None if text(pane, cx).contains("welcome(") => all_back(pane, cx),
                None => {}
            }
            cx.simulate_keystrokes("escape");
            std::thread::sleep(Duration::from_millis(200));
            false
        });
        eprintln!("    {last:?}; {:?}", super::going::said(pane, cx));
        if !has_all {
            return false;
        }
        cx.simulate_prompt_answer("Rename");
        let other = bench.folder.path().join("repo").join(self.other.0);
        let is_done = comes(cx, |cx| {
            text(pane, cx).contains("welcome(")
                && fs::read_to_string(&other).unwrap().contains("welcome(")
        });
        // The other file isn't open: that it changed, the server hears by the
        // folder's watcher, or it would find the new name unknown.
        go(pane, "welcome(", cx);
        let is_known = comes(cx, |cx| {
            hovered(pane, cx).contains(self.about) || {
                cx.simulate_keystrokes("escape");
                press("editor.showHover", cx);
                false
            }
        });
        let is_right = comes(cx, |cx| has_no_problem(pane, cx));
        eprintln!("    {}", hovered(pane, cx).replace('\n', " / "));
        is_done && is_known && is_right
    }

    fn formats(&self, pane: &Pane, cx: &mut VisualTestContext) -> bool {
        let before = text(pane, cx);
        go(pane, self.marks[0], cx);
        cx.simulate_input("     ");
        press("editor.format", cx);
        let is_done = comes(cx, |cx| text(pane, cx) == before);
        eprintln!("    {:?}", text(pane, cx));
        is_done
    }

    fn begins_again(&self, pane: &Pane, cx: &mut VisualTestContext) -> bool {
        pane.update(cx, EditorPane::restart_server);
        go(pane, "welcome(", cx);
        cx.simulate_keystrokes("escape");
        comes(cx, |cx| status(pane, cx) != Some(Status::Running))
            && comes(cx, |cx| status(pane, cx) == Some(Status::Running))
            && comes(cx, |cx| {
                press("editor.showHover", cx);
                comes(cx, |cx| !hovered(pane, cx).is_empty())
                    && hovered(pane, cx).contains(self.about)
            })
    }

    fn walk(&self, bench: &Bench, cx: &mut TestAppContext) {
        for (name, text) in self.project.iter().chain([&self.other]) {
            bench.write(name, text);
        }
        let options = Options { breadcrumb: true, ..bench.options() };
        let begun = Instant::now();
        let (pane, cx) = bench.open_only(self.open.0, self.open.1, options, cx);
        let pane = &pane;
        comes(cx, |cx| matches!(status(pane, cx), Some(Status::Running | Status::Missing)));
        let name = pane.read_with(cx, |pane, _| pane.server_words());
        eprintln!(
            "{}: {:?}, {:?} after {:?}",
            self.open.0,
            status(pane, cx),
            name,
            begun.elapsed()
        );
        if status(pane, cx) == Some(Status::Missing) {
            return;
        }
        let mut fails = Vec::new();
        let mut step = |what: &'static str, is_done: bool, begun: Instant| {
            eprintln!("  {} {what}, {:?}", if is_done { "+" } else { "-" }, begun.elapsed());
            if !is_done {
                fails.push(what);
            }
        };
        let now = Instant::now;
        let begun = now();
        step("hover", self.says_what_it_is(pane, cx), begun);
        let begun = now();
        step("problems", self.is_told_of_mistakes(pane, cx), begun);
        let begun = now();
        step("completion", self.completes(pane, cx), begun);
        let begun = now();
        step("signature", self.says_what_it_takes(pane, cx), begun);
        let begun = now();
        step("definition", self.goes_to_it(pane, cx), begun);
        let begun = now();
        step("references", self.lists_its_places(pane, cx), begun);
        let begun = now();
        step("symbols", self.lists_the_symbols(pane, cx), begun);
        let begun = now();
        step("rename", self.renames_it(bench, pane, cx), begun);
        let begun = now();
        step("format", self.formats(pane, cx), begun);
        let begun = now();
        step("restart", self.begins_again(pane, cx), begun);
        let begun = now();
        bench.servers.shutdown();
        step("end", comes(cx, |_| bench.runs_nothing()), begun);
        assert_eq!(fails, self.lacks);
    }
}

fn bench() -> Option<Bench> {
    std::env::var_os("OVERTERM_LSP_TESTS")?;
    let bench = Bench::with_installed();
    zeds_downloads(&bench);
    Some(bench)
}

/// The servers Zed downloaded for itself, in the person's own home, for the
/// languages that have none on the `PATH`: the bench's home is an empty one,
/// where the app would look for them. Only what is already there is run.
fn zeds_downloads(bench: &Bench) {
    let Some(home) = std::env::var_os("HOME").map(std::path::PathBuf::from) else { return };
    let zed = if cfg!(target_os = "macos") {
        home.join("Library/Application Support/Zed")
    } else {
        home.join(".local/share/zed")
    };
    let path = std::env::var_os("PATH").unwrap_or_default();
    let on_path = |names: &[&str]| {
        std::env::split_paths(&path)
            .any(|folder| names.iter().any(|name| folder.join(name).is_file()))
    };
    let languages = zed.join("languages");
    if !on_path(&["gopls"]) {
        let newest = fs::read_dir(languages.join("gopls"))
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path());
        let newest = newest.filter(|path| path.is_file()).max();
        if let Some(gopls) = newest {
            bench.servers.set_program("go", Some((gopls, Vec::new())));
        }
    }
    let Some(node) =
        std::env::split_paths(&path).map(|folder| folder.join("node")).find(|node| node.is_file())
    else {
        return;
    };
    let scripts = [
        (
            "typescript",
            &["typescript-language-server", "vtsls"][..],
            "vtsls/node_modules/@vtsls/language-server/bin/vtsls.js",
        ),
        (
            "python",
            &["basedpyright-langserver", "pyright-langserver"][..],
            "basedpyright/node_modules/basedpyright/langserver.index.js",
        ),
    ];
    for (language, names, script) in scripts {
        let script = languages.join(script);
        if !on_path(names) && script.is_file() {
            let arguments = vec![script.to_string_lossy().into_owned(), "--stdio".to_owned()];
            bench.servers.set_program(language, Some((node.clone(), arguments)));
        }
    }
}

#[gpui::test]
#[ignore = "a real server"]
fn clangd(cx: &mut TestAppContext) {
    let Some(bench) = bench() else { return };
    let folder = bench.folder.path().canonicalize().unwrap().join("repo");
    let command = |name: &str| json!({"directory": folder, "file": name, "arguments": ["c++", "-std=c++17", "-c", name]});
    let commands = json!([command("main.cpp"), command("add.cpp")]);
    bench.write("compile_commands.json", &commands.to_string());
    let case = Case {
        project: &[(
            "add.cpp",
            "#include \"add.h\"\nint add(int first, int second) { return first + second; }\n",
        )],
        other: ("add.h", "/// Adds them.\nint add(int first, int second);\n"),
        open: (
            "main.cpp",
            "#include \"add.h\"\nint main() {\n  int none = 0;\n  /* 🎉 é */ return add(none, 2);\n}\n",
        ),
        function: "add",
        about: "Adds them",
        second: "<int second>",
        first: "1, ",
        symbol: "main",
        defined: "add.cpp",
        references: 3,
        renamed: "3 places in 3 files",
        lacks: &[],
        marks: COMMENT,
    };
    case.walk(&bench, cx);
}

#[gpui::test]
#[ignore = "a real server"]
fn gopls(cx: &mut TestAppContext) {
    let Some(bench) = bench() else { return };
    let case = Case {
        project: &[("go.mod", "module example.com/acme\n\ngo 1.21\n")],
        other: (
            "greeting.go",
            "package main\n\n// greeting says hello.\nfunc greeting(name string, times int) string \
             {\n\treturn \"hello \" + name\n}\n",
        ),
        open: (
            "main.go",
            "package main\n\nfunc main() {\n\t/* 🎉 é */ println(greeting(\"é\", 2))\n}\n",
        ),
        function: "greeting",
        about: "says hello",
        second: "<times int>",
        first: "\"é\", ",
        symbol: "main",
        defined: "greeting.go",
        references: 2,
        // With the word in the comment.
        renamed: "3 places in 2 files",
        lacks: &[],
        marks: COMMENT,
    };
    case.walk(&bench, cx);
}

/// A package that needs no other.
#[gpui::test]
#[ignore = "a real server"]
fn sourcekit_lsp(cx: &mut TestAppContext) {
    let Some(bench) = bench() else { return };
    let case = Case {
        project: &[(
            "Package.swift",
            "// swift-tools-version:5.9\nimport PackageDescription\n\nlet package = Package(name: \
             \"acme\", targets: [.executableTarget(name: \"acme\")])\n",
        )],
        other: (
            "Sources/acme/Greeting.swift",
            "/// Says hello.\nfunc greeting(name: String, times: Int) -> String {\n    return \
             \"hello \" + name\n}\n",
        ),
        open: (
            "Sources/acme/main.swift",
            "func begin() {\n    /* 🎉 é */ print(greeting(name: \"é\", times: 2))\n}\n\nbegin()\n",
        ),
        function: "greeting",
        about: "Says hello",
        second: "<times: Int>",
        first: "name: \"é\", ",
        symbol: "begin",
        defined: "Greeting.swift",
        references: 2,
        renamed: "2 places in 2 files",
        lacks: &[],
        marks: COMMENT,
    };
    case.walk(&bench, cx);
}

/// vtsls, Zed's or one that is installed. The files are scripts, not modules:
/// renamed at a call, an imported function gets an alias in that file alone
/// (`greeting as welcome`), as `typescript.preferences.useAliasesForRenames`
/// has it by default; a script's is one name for all of them.
#[gpui::test]
#[ignore = "a real server"]
fn typescript(cx: &mut TestAppContext) {
    let Some(bench) = bench() else { return };
    let case = Case {
        project: &[("tsconfig.json", "{\"compilerOptions\": {\"strict\": true}}\n")],
        other: (
            "greeting.ts",
            "/** Says hello. */\nfunction greeting(name: string, times: number): string {\n    \
             return \"hello \" + name;\n}\n",
        ),
        open: (
            "main.ts",
            "function begin() {\n    void \"🎉 é\"; console.log(greeting(\"é\", 2));\n}\n\nbegin();\n",
        ),
        function: "greeting",
        about: "Says hello",
        second: "<times: number>",
        first: "\"é\", ",
        symbol: "begin",
        defined: "greeting.ts",
        references: 2,
        renamed: "2 places in 2 files",
        // What an item is, it says only when the item is resolved, which
        // neither this app nor the Swift one asks.
        lacks: &["completion"],
        marks: ["void ", "\"; "],
    };
    case.walk(&bench, cx);
}

/// basedpyright, Zed's or one that is installed; or pyright. The function is
/// used twice, so that its import is still used while the call is wrong.
#[gpui::test]
#[ignore = "a real server"]
fn python(cx: &mut TestAppContext) {
    let Some(bench) = bench() else { return };
    let case = Case {
        project: &[("pyproject.toml", "[tool.basedpyright]\ntypeCheckingMode = \"standard\"\n")],
        other: (
            "greeting.py",
            "def greeting(name: str, times: int) -> str:\n    \"\"\"Says hello.\"\"\"\n    return \
             \"hello \" + name\n",
        ),
        open: (
            "main.py",
            "from greeting import greeting\n\n\ndef begin() -> None:\n    _ = \"🎉 é\"; \
             print(greeting(\"é\", 2))\n\n\nbegin()\nprint(greeting)\n",
        ),
        function: "greeting",
        about: "Says hello",
        second: "<times: int>",
        first: "\"é\", ",
        symbol: "begin",
        defined: "greeting.py",
        references: 4,
        renamed: "4 places in 2 files",
        // What an item is, it says only when the item is resolved, which
        // neither this app nor the Swift one asks; and it has no formatter.
        lacks: &["completion", "format"],
        marks: ["_ = ", "\"; "],
    };
    case.walk(&bench, cx);
}
