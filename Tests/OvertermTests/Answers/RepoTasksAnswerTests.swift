import XCTest

@testable import Overterm
@testable import OvertermCore

/// A checkout's entry points as Run… offers them, for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md): `RepoTasks` — a Makefile's
/// targets, package.json's scripts, a justfile's recipes — read from the
/// checkout's files alone, in a folder of the test's own. Every file here is
/// made up.
@MainActor
final class RepoTasksAnswerTests: XCTestCase {
    // MARK: RepoTasks

    static let makefiles = [
        "", "build:\n\techo\n",
        "# A comment\nBIN := overterm\nVERSION ?= $(shell cat VERSION)\nCFLAGS += -O2\nexport PATH := $(PWD)/bin:$(PATH)\ninclude common.mk\n-include local.mk\n\n.PHONY: build test clean lint\n.DEFAULT_GOAL := build\n\nbuild: deps ## Build the app\n\tswift build\n\ntest: build\n\tswift test\n\n$(BIN): main.o\n\tcc -o $@ $^\n\n%.o: %.c\n\tcc -c $<\n\n.c.o:\n\tcc -c $<\n\nclean lint:\n\trm -rf .build\n\nbuild/out.txt: build\n\ttouch $@\n\nindex.html: page.md\n\tpandoc $< > $@\n\ntest: VERBOSE = 1\n\ndefine HELP\nfake: not a rule\nendef\n\nifeq ($(CI),true)\nci: test\nendif\n",
        "SOURCES = a.c \\\n  b.c\nall:: one \\\n  two\nrelease.zip: all\n.PHONY: release.zip\n",
        "a: ##   \nb: ## doc # more\nc:##x\n", "override define X\nno: rule\nendef\nyes:\n", "export define Y\nhidden:\nendef\nshown:\n",
        "define A\ndefine B\nin: b\nendef\nstill: a\nendef\nout:\n", "t: export X = 1\nu: override Y := 2\nv: a b = c\nw: ; echo a=b\nx: $(A=B)\n",
        "a\\#b: c\nd: e\n", "dup: one\ndup: two ## second\n", "  indented: yes\n", "win:\r\n\techo\r\nwin2: \\\r\n  x\r\n",
        "p(q): r\ns=t: u\n", "${X}: y\nz: ${W:a=b}\n", "trail: \\", "v :: w\n", "café: x\n", "a b c: d\n.PHONY: a\n", "\t\nx:\n",
    ]

    static let packages = [
        "", "not json", #"{"name":"x"}"#, #"{"name":"x","scripts":{"test":"vitest","build":"tsc","prebuild":"rm -rf dist","postinstall":"x","dev":"vite"}}"#,
        #"{"scripts":{"":"empty","a":1,"b":null,"pre":"p","post":"q","prepre":"x","c":"ok"}}"#, #"{"scripts":[]}"#, "[]",
        #"{"scripts":{"Zeta":"z","alpha":"a","Beta":"b","éclair":"e","_x":"u","10":"n","9":"m"}}"#, #"{"scripts":{"x":"a","x":"b"}}"#,
        #"{"scripts":{"lint:fix":"eslint --fix","a b":"echo","it's":"echo"}}"#,
    ]

    static let justfiles = [
        "",
        "set shell := [\"zsh\", \"-c\"]\nversion := \"1.0\"\nalias b := build\nimport 'other.just'\nmod tools\n\n# Build everything\nbuild target='debug' *flags:\n    cargo build {{flags}}\n\n@deploy env region=\"eu-west-1\": build\n    ./deploy.sh {{env}}\n\n_helper:\n    echo hidden\n\n[private]\nsecret:\n    echo hidden\n\n[group('ci')]\ntest +files:\n    cargo test {{files}}\n",
        "fmt:\n    cargo fmt\n", "#!/usr/bin/env just\nx:\n", "# doc\n\ny:\n", "[group('a'), private]\nz:\n[ private ]\nw:\nv:\n",
        "name = \"old\"\nn2 := 1\nexport X := 1\nset x\n", "set:\nalias:\n", "a (b c): d\n", "q x='a:b' y=\"c d\":\n", "dup:\ndup:\n", "9bad:\nok-1:\n",
        "noColon\n", "win:\r\n# c\r\nw2:\r\n", "[linux]\n# doc after attr\nl:\n", "x:=1\nx2 :=1\n",
    ]

    func testRepoTasks() throws {
        SharedAnswers.check(
            "snippets", "make-targets",
            Self.makefiles.map { text in
                .init(["text": text], MakefileTargets.parse(text).map { ["name": $0.name, "comment": $0.comment as Any? ?? NSNull(), "phony": $0.phony] })
            })
        SharedAnswers.check(
            "snippets", "package-scripts", Self.packages.map { text in .init(["text": text], PackageScripts.parse(Data(text.utf8)).map { [$0.name, $0.body] }) })
        let runners: [([String], String?)] = [
            (["package.json", "pnpm-lock.yaml"], nil), (["yarn.lock"], nil), (["package-lock.json"], nil), (["npm-shrinkwrap.json"], nil),
            (["bun.lockb"], nil), (["bun.lock"], nil), (["yarn.lock", "pnpm-lock.yaml"], nil), ([], #"{"packageManager":"pnpm@9.1.0"}"#),
            ([], #"{"packageManager":"make@1"}"#), ([], #"{"packageManager":"just"}"#), ([], #"{"packageManager":"yarn"}"#),
            ([], #"{"packageManager":"bun@1+sha"}"#), ([], #"{"packageManager":3}"#), ([], "not json"), ([], nil),
            (["package-lock.json"], #"{"packageManager":"pnpm@9"}"#),
        ]
        SharedAnswers.check(
            "snippets", "package-runner",
            runners.map { files, json in
                .init(
                    ["files": files, "packageJSON": json as Any? ?? NSNull()],
                    PackageScripts.runner(files: Set(files), packageJSON: json.map { Data($0.utf8) }).rawValue)
            })
        SharedAnswers.check(
            "snippets", "just-recipes",
            Self.justfiles.map { text in
                .init(["text": text], JustRecipes.parse(text).map { ["name": $0.name, "parameters": $0.parameters, "comment": $0.comment as Any? ?? NSNull()] })
            })
        var commands: [SharedAnswers.Case] = []
        for tool in RepoTask.Tool.allCases {
            for name in ["build", "lint:fix", "a b", "it's", "x\ny"] {
                let task = RepoTask(tool: tool, name: name)
                commands.append(.init(["tool": tool.rawValue, "name": name], ["command": task.command, "label": tool.label]))
            }
        }
        SharedAnswers.check("snippets", "task-command", commands)

        let folders: [[String: String]] = [
            [:], ["Makefile": "build:\n\techo\n", "package.json": #"{"scripts":{"dev":"vite"}}"#, "yarn.lock": "", "justfile": "fmt:\n    cargo fmt\n"],
            ["Makefile": "include other.mk\nhere:\n\techo\n", "other.mk": "there:\n\techo\n"],
            // No two names that differ only in case: the Mac's disk takes them for one.
            ["GNUmakefile": "gnu:\n", "Makefile": "upper:\n"], ["makefile": "lower:\n"], ["Justfile": "j:\n", ".justfile": "dot:\n"], ["JUSTFILE": "# Doc\nloud a b:\n"],
            ["package.json": "not json", "pnpm-lock.yaml": ""], ["package.json": #"{"scripts":{"b":"x","a":"y"},"packageManager":"bun@1"}"#],
            ["justfile": "# Build it\nbuild target='debug':\n    x\nplain:\n# Only doc\ndoc:\n"],
        ]
        var reads: [SharedAnswers.Case] = []
        let manager = FileManager.default
        let base = manager.temporaryDirectory.appendingPathComponent("overterm-repo-tasks-\(UUID().uuidString)")
        defer { try? manager.removeItem(at: base) }
        func read(_ files: [String: String], links: [String: String] = [:], large: String? = nil) throws -> Any {
            try? manager.removeItem(at: base)
            let root = base.appendingPathComponent("repo")
            let outside = base.appendingPathComponent("outside")
            try manager.createDirectory(at: root, withIntermediateDirectories: true)
            try manager.createDirectory(at: outside, withIntermediateDirectories: true)
            for (name, text) in files { try Data(text.utf8).write(to: root.appendingPathComponent(name)) }
            for (name, text) in links {
                try Data(text.utf8).write(to: outside.appendingPathComponent(name))
                try manager.createSymbolicLink(at: root.appendingPathComponent(name), withDestinationURL: outside.appendingPathComponent(name))
            }
            if let large {
                let text = String(repeating: "x:\n", count: RepoTasks.maxBytes / 3 + 10)
                try Data(text.utf8).write(to: root.appendingPathComponent(large))
            }
            return RepoTasks.read(in: root).map { [$0.tool.rawValue, $0.name, $0.detail as Any? ?? NSNull()] }
        }
        for files in folders { reads.append(.init(["files": files, "links": [String: String](), "large": NSNull()], try read(files))) }
        let linked: [([String: String], [String: String], String?)] = [
            ([:], ["Makefile": "evil:\n\techo\n"], nil), (["justfile": "j:\n"], ["Makefile": "evil:\n"], "package.json"),
            (["makefile": "lower:\n"], ["GNUmakefile": "evil:\n"], nil), ([:], ["package.json": #"{"scripts":{"evil":"x"}}"#], nil), ([:], [:], "Makefile"),
            (["makefile": "fallback:\n"], [:], "GNUmakefile"),
        ]
        for (files, links, large) in linked {
            reads.append(.init(["files": files, "links": links, "large": large as Any? ?? NSNull()], try read(files, links: links, large: large)))
        }
        SharedAnswers.check("snippets", "tasks-read", reads)
    }
}
