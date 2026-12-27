import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermShell

/// Run… on a file (EDIT-N5): the checkout's entry points read from its
/// files alone, and snippets' file fields filled and quoted.
final class RunOnFileTests: XCTestCase {
    // MARK: Makefile

    func testMakefileTargetsSkipVariablesPatternsAndSpecialTargets() {
        let text = """
            # A comment: not a target
            BIN := overterm
            VERSION ?= $(shell cat VERSION)
            CFLAGS += -O2
            export PATH := $(PWD)/bin:$(PATH)
            include common.mk
            -include local.mk

            .PHONY: build test clean lint
            .DEFAULT_GOAL := build

            build: deps ## Build the app
            \tswift build

            test: build
            \tswift test

            $(BIN): main.o
            \tcc -o $@ $^

            %.o: %.c
            \tcc -c $<

            .c.o:
            \tcc -c $<

            clean lint:
            \trm -rf .build

            build/out.txt: build
            \ttouch $@

            index.html: page.md
            \tpandoc $< > $@

            test: VERBOSE = 1

            define HELP
            fake: not a rule
            endef

            ifeq ($(CI),true)
            ci: test
            endif
            """
        let targets = MakefileTargets.parse(text)
        XCTAssertEqual(targets.map(\.name), ["build", "test", "clean", "lint", "ci"])
        XCTAssertEqual(targets.first?.comment, "Build the app")
        XCTAssertTrue(targets.allSatisfy(\.phony) == false)
        XCTAssertTrue(targets.first { $0.name == "build" }?.phony == true)
    }

    func testMakefileContinuationsAndDoubleColonRules() {
        let text = "SOURCES = a.c \\\n  b.c\nall:: one \\\n  two\nrelease.zip: all\n.PHONY: release.zip\n"
        XCTAssertEqual(MakefileTargets.parse(text).map(\.name), ["all", "release.zip"], "a dotted name runs when it is phony")
    }

    func testWindowsLineEndingsReadEveryTargetAndRecipe() {
        let makefile = "build: ## Build it\r\n\tswift build\r\ntest:\r\n\tswift test\r\n.PHONY: build\r\n"
        let targets = MakefileTargets.parse(makefile)
        XCTAssertEqual(targets.map(\.name), ["build", "test"])
        XCTAssertEqual(targets.first?.comment, "Build it")
        XCTAssertEqual(targets.first?.phony, true)
        let justfile = "# Build everything\r\nbuild target='debug':\r\n    cargo build\r\ntest:\r\n    cargo test\r\n"
        let recipes = JustRecipes.parse(justfile)
        XCTAssertEqual(recipes.map(\.name), ["build", "test"])
        XCTAssertEqual(recipes.first?.parameters, ["target='debug'"])
        XCTAssertEqual(recipes.first?.comment, "Build everything")
    }

    func testIncludesAreNotFollowed() throws {
        let root = try scratch()
        try "include other.mk\nhere:\n\techo\n".write(to: root.appendingPathComponent("Makefile"), atomically: true, encoding: .utf8)
        try "there:\n\techo\n".write(to: root.appendingPathComponent("other.mk"), atomically: true, encoding: .utf8)
        XCTAssertEqual(RepoTasks.read(in: root).map(\.name), ["here"])
    }

    // MARK: package.json

    func testPackageScriptsSortedWithoutHooks() {
        let json = Data(#"{"name":"x","scripts":{"test":"vitest","build":"tsc","prebuild":"rm -rf dist","postinstall":"x","dev":"vite"}}"#.utf8)
        let scripts = PackageScripts.parse(json)
        XCTAssertEqual(scripts.map(\.name), ["build", "dev", "postinstall", "test"], "prebuild runs with build; postinstall has no install script")
        XCTAssertEqual(scripts.first?.body, "tsc")
        XCTAssertTrue(PackageScripts.parse(Data("not json".utf8)).isEmpty)
        XCTAssertTrue(PackageScripts.parse(Data(#"{"name":"x"}"#.utf8)).isEmpty)
    }

    func testPackageManagerByLockfile() {
        XCTAssertEqual(PackageScripts.runner(files: ["package.json", "pnpm-lock.yaml"], packageJSON: nil), .pnpm)
        XCTAssertEqual(PackageScripts.runner(files: ["yarn.lock"], packageJSON: nil), .yarn)
        XCTAssertEqual(PackageScripts.runner(files: ["package-lock.json"], packageJSON: nil), .npm)
        XCTAssertEqual(PackageScripts.runner(files: ["bun.lockb"], packageJSON: nil), .bun)
        XCTAssertEqual(PackageScripts.runner(files: [], packageJSON: Data(#"{"packageManager":"pnpm@9.1.0"}"#.utf8)), .pnpm)
        XCTAssertEqual(PackageScripts.runner(files: [], packageJSON: Data(#"{"packageManager":"make@1"}"#.utf8)), .npm)
        XCTAssertEqual(PackageScripts.runner(files: [], packageJSON: nil), .npm)
        XCTAssertEqual(RepoTask(tool: .pnpm, name: "build").command, "pnpm run build")
        XCTAssertEqual(RepoTask(tool: .yarn, name: "lint:fix").command, "yarn run lint:fix")
        XCTAssertEqual(RepoTask(tool: .npm, name: "a b").command, "npm run 'a b'")
    }

    // MARK: justfile

    func testJustRecipesWithParametersAndPrivateOnes() {
        let text = """
            set shell := ["zsh", "-c"]
            version := "1.0"
            alias b := build
            import 'other.just'
            mod tools

            # Build everything
            build target='debug' *flags:
                cargo build {{flags}}

            @deploy env region="eu-west-1": build
                ./deploy.sh {{env}}

            _helper:
                echo hidden

            [private]
            secret:
                echo hidden

            [group('ci')]
            test +files:
                cargo test {{files}}
            """
        let recipes = JustRecipes.parse(text)
        XCTAssertEqual(recipes.map(\.name), ["build", "deploy", "test"])
        XCTAssertEqual(recipes[0].parameters, ["target='debug'", "*flags"])
        XCTAssertEqual(recipes[0].comment, "Build everything")
        XCTAssertEqual(recipes[1].parameters, ["env", #"region="eu-west-1""#])
        XCTAssertNil(recipes[1].comment)
        XCTAssertEqual(recipes[2].parameters, ["+files"])
        XCTAssertEqual(RepoTask(tool: .just, name: "deploy").command, "just deploy")
    }

    // MARK: Reading

    func testReadsTheCheckoutsFilesOnlyAndBounded() throws {
        let root = try scratch()
        try "build:\n\techo\n".write(to: root.appendingPathComponent("Makefile"), atomically: true, encoding: .utf8)
        try #"{"scripts":{"dev":"vite"}}"#.write(to: root.appendingPathComponent("package.json"), atomically: true, encoding: .utf8)
        try "".write(to: root.appendingPathComponent("yarn.lock"), atomically: true, encoding: .utf8)
        try "fmt:\n    cargo fmt\n".write(to: root.appendingPathComponent("justfile"), atomically: true, encoding: .utf8)
        XCTAssertEqual(RepoTasks.read(in: root).map(\.command), ["make build", "yarn run dev", "just fmt"])

        // Over the limit: not read at all.
        let big = String(repeating: "x:\n", count: RepoTasks.maxBytes / 3 + 10)
        try big.write(to: root.appendingPathComponent("Makefile"), atomically: true, encoding: .utf8)
        XCTAssertFalse(RepoTasks.read(in: root).contains { $0.tool == .make })

        // A symlink out of the checkout: not followed.
        let outside = try scratch()
        try "evil:\n\techo\n".write(to: outside.appendingPathComponent("Makefile"), atomically: true, encoding: .utf8)
        try FileManager.default.removeItem(at: root.appendingPathComponent("Makefile"))
        try FileManager.default.createSymbolicLink(at: root.appendingPathComponent("Makefile"), withDestinationURL: outside.appendingPathComponent("Makefile"))
        XCTAssertFalse(RepoTasks.read(in: root).contains { $0.tool == .make })
    }

    // MARK: Snippets' file fields

    func testFileFieldsFilledAndQuoted() {
        let root = URL(fileURLWithPath: "/tmp/repo")
        let values = FileSnippets.values(file: root.appendingPathComponent("src/my file.swift"), root: root, line: 12, selection: "it's")
        XCTAssertEqual(values["file"], "'src/my file.swift'")
        XCTAssertEqual(values["line"], "12")
        XCTAssertEqual(values["selection"], #"'it'\''s'"#)
        XCTAssertEqual(
            FileSnippets.fill("swift test --filter {{ selection }} {{file}}:{{line}}", values: values),
            #"swift test --filter 'it'\''s' 'src/my file.swift':12"#)

        let plain = FileSnippets.values(file: root.appendingPathComponent("a.go"), root: root, line: nil, selection: "")
        XCTAssertEqual(plain, ["file": "a.go"], "no line from the tree, nothing selected: both asked")
        XCTAssertEqual(FileSnippets.unfilled("go test {{file}} -run {{selection}} {{count}}", values: plain), ["selection", "count"])
        XCTAssertEqual(FileSnippets.values(file: root.appendingPathComponent("x\ny"), root: root, line: nil, selection: nil)["file"], #"$'x\x0Ay'"#)
    }

    func testFillIsOnePass() {
        // A file named with braces is never read again as a placeholder.
        XCTAssertEqual(FileSnippets.fill("cat {{file}} {{other}}", values: ["file": "'{{other}}'"]), "cat '{{other}}' {{other}}")
    }

    func testWhichSnippetsAreAboutAFile() {
        XCTAssertTrue(FileSnippets.isAboutAFile("vim +{{line}} {{file}}"))
        XCTAssertTrue(FileSnippets.isAboutAFile("echo {{ selection }}"))
        XCTAssertFalse(FileSnippets.isAboutAFile("deploy {{service}}"))
        XCTAssertFalse(FileSnippets.isAboutAFile("echo file"))
    }

    func testTypedInTheCheckout() {
        let root = URL(fileURLWithPath: "/tmp/my repo")
        XCTAssertEqual(FileSnippets.typed("make build", root: root, cwd: "/tmp/my repo"), "make build")
        XCTAssertEqual(FileSnippets.typed("make build", root: root, cwd: "/tmp"), "(cd '/tmp/my repo' && make build)")
        XCTAssertEqual(FileSnippets.typed("make build", root: root, cwd: nil), "(cd '/tmp/my repo' && make build)")
    }

    @MainActor func testTheSheetFiltersAndNamesItsGroups() {
        let model = RunOnFileModel(
            file: URL(fileURLWithPath: "/r/a.swift"), root: URL(fileURLWithPath: "/r"), target: "Typed into “zsh”.",
            choices: [
                RunOnFileChoice(task: RepoTask(tool: .make, name: "build")),
                RunOnFileChoice(task: RepoTask(tool: .just, name: "fmt")),
                RunOnFileChoice(snippet: Snippet(name: "Open at line", command: "vim +{{line}} {{file}}"), preview: "vim +3 a.swift"),
            ])
        XCTAssertEqual(model.groups, ["Makefile", "justfile", "Snippets"])
        model.filter = "VIM"
        XCTAssertEqual(model.shown.map(\.title), ["Open at line"])
        var chosen: RunOnFileChoice?
        model.choose = { chosen = $0 }
        model.chooseSelected()
        XCTAssertEqual(chosen?.title, "Open at line", "the selection filtered away: the first shown")
    }

    private func scratch() throws -> URL {
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("run-on-file-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        addTeardownBlock { try? FileManager.default.removeItem(at: url) }
        return url
    }
}
