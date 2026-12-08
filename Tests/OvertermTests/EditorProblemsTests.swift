import XCTest

@testable import Overterm
@testable import OvertermCore

/// EDIT-N9: every open file's problems in one list — grouped, ordered,
/// capped — and what Ask an Agent to Fix These… hands an agent.
@MainActor
final class EditorProblemsTests: XCTestCase {
    private typealias Problem = EditorProblems.Problem

    private func problem(
        _ file: Int, _ path: String, _ line: Int, _ severity: EditorDiagnostic.Severity, _ message: String, source: String? = "gopls", column: Int = 1
    ) -> Problem {
        Problem(file: file, path: path, line: line, column: column, severity: severity, message: message, source: source, location: line * 10)
    }

    private var files: [EditorProblems.File] {
        [
            EditorProblems.File(
                id: 0, path: "b/warn.go",
                problems: [problem(0, "b/warn.go", 9, .warning, "unused variable"), problem(0, "b/warn.go", 2, .hint, "could be shorter")]),
            EditorProblems.File(id: 1, path: "clean.go", problems: []),
            EditorProblems.File(
                id: 2, path: "infra/main.tf",
                problems: [
                    problem(2, "infra/main.tf", 30, .warning, "deprecated argument", source: "terraform"),
                    problem(2, "infra/main.tf", 12, .error, "missing required argument", source: "terraform"),
                    problem(2, "infra/main.tf", 4, .error, "unsupported block", source: "terraform", column: 3),
                ]),
            EditorProblems.File(id: 3, path: "a/also.go", problems: [problem(3, "a/also.go", 1, .warning, "shadowed")]),
        ]
    }

    // MARK: The list

    func testFilesWithErrorsComeFirstAndAFilesErrorsBeforeItsWarnings() {
        let list = EditorProblems.list(files)
        XCTAssertEqual(list.groups.map(\.path), ["infra/main.tf", "a/also.go", "b/warn.go"], "errors first, then by path; a clean file has no group")
        XCTAssertEqual(list.groups[0].problems.map(\.message), ["unsupported block", "missing required argument", "deprecated argument"])
        XCTAssertEqual(list.groups[2].problems.map(\.message), ["unused variable", "could be shorter"])
        XCTAssertEqual([list.count, list.errors, list.warnings, list.omitted], [6, 2, 3, 0])
        XCTAssertEqual(EditorProblems.counts(list.groups[0]), "2 errors, 1 warning")
        XCTAssertEqual(EditorProblems.counts(list.groups[2]), "1 warning, 1 note")
        XCTAssertEqual(list.groups[0].problems[0].place, "infra/main.tf:4:3")
    }

    func testTheRowsAreAFilesTitleThenItsProblems() {
        let rows = EditorProblems.rows(EditorProblems.list(files))
        XCTAssertEqual(rows.count, 9)
        guard case .file(let first) = rows[0], case .problem(let second) = rows[1], case .file(let next) = rows[4] else { return XCTFail("\(rows)") }
        XCTAssertEqual([first.path, second.message, next.path], ["infra/main.tf", "unsupported block", "a/also.go"])
        let theme = EditorViewController.makeTheme(background: .black)
        let title = EditorViewController.problemItem(rows[0], theme: theme)
        XCTAssertEqual([title.title, title.detail, title.badge], ["infra/main.tf", "2 errors, 1 warning", ""])
        let item = EditorViewController.problemItem(rows[1], theme: theme)
        XCTAssertEqual([item.title, item.detail, item.badge], ["unsupported block", "infra/main.tf:4:3 · terraform", "err"])
    }

    func testPastTheCapTheLeastSevereAreLeftOutAndCounted() {
        let list = EditorProblems.list(files, cap: 4)
        XCTAssertEqual(list.count, 4)
        XCTAssertEqual(list.omitted, 2)
        XCTAssertEqual(list.errors, 2, "every error stays")
        XCTAssertEqual(list.problems.map(\.severity).max(), .warning, "the hint went first")
        XCTAssertEqual(list.groups.map(\.path), ["infra/main.tf", "b/warn.go"], "a file with nothing left has no group")
        XCTAssertEqual(EditorProblems.list(files, cap: 0).groups, [])
        XCTAssertEqual(EditorProblems.rowCap, 500)
    }

    func testTheFilterIsEveryWordInSeverityPlaceMessageOrSource() {
        let list = EditorProblems.list(files)
        func messages(_ query: String) -> [String] { EditorProblems.matching(list, query: query).problems.map(\.message) }
        XCTAssertEqual(messages("").count, 6)
        XCTAssertEqual(messages("error"), ["unsupported block", "missing required argument"])
        XCTAssertEqual(messages("TERRAFORM warning"), ["deprecated argument"])
        XCTAssertEqual(messages("warn.go"), ["unused variable", "could be shorter"])
        XCTAssertEqual(messages("main.tf:12"), ["missing required argument"])
        XCTAssertTrue(EditorProblems.matching(list, query: "nothing like it").isEmpty)
        XCTAssertEqual(EditorProblems.matching(list, query: "gopls").groups.map(\.path), ["a/also.go", "b/warn.go"])
    }

    func testAPathIsSaidUnderItsCheckout() {
        XCTAssertEqual(EditorProblems.shownPath("/work/app/Sources/a.swift", root: "/work/app"), "Sources/a.swift")
        XCTAssertEqual(EditorProblems.shownPath("/work/app/Sources/a.swift", root: "/work/app/"), "Sources/a.swift")
        XCTAssertEqual(EditorProblems.shownPath("/work/application/a.swift", root: "/work/app"), "/work/application/a.swift")
        XCTAssertEqual(EditorProblems.shownPath("/etc/hosts", root: nil), "/etc/hosts")
        XCTAssertEqual(EditorProblems.shownPath("/etc/hosts", root: "/"), "/etc/hosts")
    }

    // MARK: The brief

    func testTheBriefListsErrorsAndWarningsByFileWithPlaceAndSource() throws {
        let brief = try XCTUnwrap(EditorProblemsBrief(EditorProblems.list(files)))
        XCTAssertEqual(
            brief.text,
            """
            Problems the editor shows — 2 errors, 3 warnings in 3 open files:

            infra/main.tf:4:3: error: unsupported block (terraform)
            infra/main.tf:12:1: error: missing required argument (terraform)
            infra/main.tf:30:1: warning: deprecated argument (terraform)

            a/also.go:1:1: warning: shadowed (gopls)

            b/warn.go:9:1: warning: unused variable (gopls)

            1 hint or note left out.
            """)
        XCTAssertEqual(brief.subject, "2 errors, 3 warnings in 3 open files")
        XCTAssertEqual(brief.message, "Fix these problems.")
        XCTAssertNil(EditorProblemsBrief(EditorProblems.List()), "nothing to fix, nothing to ask")
    }

    func testTheBriefIsCappedWorstFirstAndSaysWhatItLeftOut() throws {
        let brief = try XCTUnwrap(EditorProblemsBrief(EditorProblems.list(files), cap: 3))
        XCTAssertTrue(brief.text.hasPrefix("Problems the editor shows — 2 errors, 1 warning in 1 open file:"), brief.text)
        XCTAssertTrue(brief.text.contains("unsupported block") && brief.text.contains("missing required argument"))
        XCTAssertTrue(brief.text.contains("infra/main.tf:30:1: warning: deprecated argument"), "the first warning in the list's order")
        XCTAssertFalse(brief.text.contains("unused variable") || brief.text.contains("shadowed"))
        XCTAssertTrue(brief.text.hasSuffix("2 more not listed: the worst 3 are. 1 hint or note left out."), brief.text)
        XCTAssertEqual(EditorProblemsBrief.cap, 50)
    }

    func testHintsAloneAreListedWhenThatIsAllThereIs() throws {
        let only = [EditorProblems.File(id: 0, path: "a.go", problems: [problem(0, "a.go", 3, .hint, "could be a const", source: nil)])]
        let brief = try XCTUnwrap(EditorProblemsBrief(EditorProblems.list(only)))
        XCTAssertEqual(brief.text, "Problems the editor shows — 1 note in 1 open file:\n\na.go:3:1: hint: could be a const")
        XCTAssertEqual(brief.message, "Fix this problem.")
    }

    func testNothingSecretReachesTheBrief() throws {
        let jwt = "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U"
        let leaky = [
            EditorProblems.File(
                id: 0, path: "config/app.yaml",
                problems: [
                    problem(0, "config/app.yaml", 2, .error, "invalid value: password=hunter2-Quokka", source: "yaml"),
                    problem(0, "config/app.yaml", 3, .warning, "unreachable postgres://app:s3cr3t-Wombat@db.internal:5432/app", source: "yaml"),
                    problem(0, "config/app.yaml", 4, .error, "bad token\n  Authorization: Bearer \(jwt)", source: "yaml"),
                ])
        ]
        let brief = try XCTUnwrap(EditorProblemsBrief(EditorProblems.list(leaky)))
        for secret in ["hunter2-Quokka", "s3cr3t-Wombat", jwt] { XCTAssertFalse(brief.text.contains(secret), secret) }
        XCTAssertTrue(brief.text.contains("config/app.yaml:2:1: error: invalid value: password="), brief.text)
        XCTAssertTrue(brief.text.contains("postgres://app:••••••@db.internal:5432/app"), brief.text)
        XCTAssertTrue(brief.text.contains("config/app.yaml:4:1: error: bad token Authorization:"), "a message's lines are one line: \(brief.text)")
    }

    func testALongMessageIsCutAndAnOrdinaryPathIsLeftAlone() {
        let long = String(repeating: "word ", count: 200)
        let line = EditorProblemsBrief.line(problem(0, "Sources/Overterm/Editor/EditorViewController+Problems.swift", 120, .warning, long, source: nil))
        XCTAssertTrue(line.hasPrefix("Sources/Overterm/Editor/EditorViewController+Problems.swift:120:1: warning: word word"), line)
        XCTAssertTrue(line.hasSuffix("…"))
        XCTAssertLessThan(line.count, 500)
    }

    // MARK: In the editor

    private var folder: URL!

    override func setUp() async throws {
        folder = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-problems-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder.appendingPathComponent("infra"), withIntermediateDirectories: true)
    }

    override func tearDown() async throws {
        try? FileManager.default.removeItem(at: folder)
    }

    private func makeEditor() -> EditorViewController {
        let editor = EditorViewController(
            theme: ChromeTheme(background: .black, foreground: .white), background: .black, foreground: .white, opener: ExternalOpener())
        _ = editor.view
        editor.workspaceRoot = { [folder] in folder }
        return editor
    }

    private func open(_ name: String, _ text: String, in editor: EditorViewController) async throws -> EditorBuffer {
        let url = folder.appendingPathComponent(name)
        try text.write(to: url, atomically: true, encoding: .utf8)
        let opened = await withCheckedContinuation { done in editor.open(url) { done.resume(returning: $0) } }
        XCTAssertTrue(opened)
        return try XCTUnwrap(editor.active)
    }

    private func turn() async {
        await withCheckedContinuation { (done: CheckedContinuation<Void, Never>) in DispatchQueue.main.async { done.resume() } }
    }

    func testEveryOpenFilesProblemsAreOneListAndARowOpensItsFileAtTheLine() async throws {
        let editor = makeEditor()
        let main = try await open("main.swift", "let a = 1\nprint(b)\nlet c = 3\n", in: editor)
        let tf = try await open("infra/main.tf", "resource \"x\" \"y\" {\n  nope = 1\n}\n", in: editor)
        _ = try await open("clean.swift", "// nothing wrong\n", in: editor)
        XCTAssertFalse(editor.paletteCommands.map(\.id).contains("editor.problems"), "no problems, no row")
        XCTAssertFalse(editor.perform("editor.problems") && editor.picker != nil)

        main.serverDiagnostics = [EditorDiagnostic(range: NSRange(location: 23, length: 1), severity: .warning, message: "never used", source: "sourcekit")]
        tf.terraformDiagnostics = [EditorDiagnostic(range: NSRange(location: 21, length: 4), severity: .error, message: "Unsupported argument", source: nil)]
        XCTAssertTrue(editor.paletteCommands.map(\.id).contains("editor.problems"))

        // The file showing has none: its own list is every open file's.
        editor.statusBar.onProblems?()
        XCTAssertEqual(editor.problemsList?.scope, .openFiles)
        editor.picker?.dismiss()
        XCTAssertNil(editor.problemsList)

        XCTAssertTrue(editor.perform("editor.problems"))
        var picker = try XCTUnwrap(editor.picker)
        XCTAssertEqual(picker.identifier?.rawValue, "problems")
        XCTAssertEqual(picker.itemTitles, ["infra/main.tf", "Unsupported argument", "main.swift", "never used"])
        let footer = try XCTUnwrap(editor.problemsList?.footer)
        XCTAssertEqual(footer.summary.stringValue, "1 error, 1 warning in 2 files")
        XCTAssertEqual(footer.scope.selectedSegment, 1)
        XCTAssertFalse(footer.scope.isEnabled(forSegment: 0), "the file showing has no problems of its own")

        // Problems arriving while it shows are listed.
        main.serverDiagnostics.append(EditorDiagnostic(range: NSRange(location: 16, length: 1), severity: .error, message: "cannot find 'b'", source: "sourcekit"))
        await turn()
        XCTAssertEqual(picker.itemTitles, ["infra/main.tf", "Unsupported argument", "main.swift", "cannot find 'b'", "never used"])
        XCTAssertEqual(footer.summary.stringValue, "2 errors, 1 warning in 2 files")

        picker.setQuery("never")
        XCTAssertEqual(picker.itemTitles, ["main.swift", "never used"])
        picker.select(row: 1)
        picker.chooseSelected()
        XCTAssertNil(editor.picker)
        XCTAssertTrue(editor.active === main, "its file is shown")
        XCTAssertEqual(editor.selectedLine, 3)

        // A file's title goes to its first problem; Terraform's says who it is.
        editor.showProblems(.openFiles)
        picker = try XCTUnwrap(editor.picker)
        XCTAssertEqual(editor.problemsList?.shown("").groups.first?.problems.first?.source, "terraform")
        picker.chooseSelected()
        XCTAssertTrue(editor.active === tf)
        XCTAssertEqual(editor.selectedLine, 2)

        // The scope's switch: this file's, then every file's again, the filter kept.
        editor.showProblems(.file)
        XCTAssertEqual(editor.picker?.itemTitles, ["Unsupported argument"])
        editor.picker?.setQuery("argument")
        editor.picker?.onTab?()
        XCTAssertEqual(editor.problemsList?.scope, .openFiles)
        XCTAssertEqual(editor.picker?.query, "argument")
        XCTAssertEqual(editor.picker?.itemTitles, ["infra/main.tf", "Unsupported argument"])

        // The last problem gone: nothing to list.
        editor.picker?.setQuery("")
        main.serverDiagnostics = []
        tf.terraformDiagnostics = []
        await turn()
        XCTAssertNil(editor.picker)
    }

    func testAskAgentToFixTheseHandsOverWhatTheListShows() async throws {
        let editor = makeEditor()
        var asked: [EditorAsk] = []
        editor.onAskAgent = { asked.append($0) }
        let main = try await open("main.swift", "let a = 1\nprint(b)\n", in: editor)
        let tf = try await open("infra/main.tf", "resource \"x\" \"y\" {\n  nope = 1\n}\n", in: editor)
        XCTAssertFalse(editor.paletteCommands.map(\.id).contains("editor.fixProblems"))
        main.serverDiagnostics = [
            EditorDiagnostic(range: NSRange(location: 16, length: 1), severity: .error, message: "cannot find 'b' in scope", source: "sourcekit")
        ]
        tf.terraformDiagnostics = [
            EditorDiagnostic(range: NSRange(location: 21, length: 4), severity: .error, message: "Unsupported argument: token=hunter2-Quokka", source: nil)
        ]
        XCTAssertTrue(editor.paletteCommands.map(\.id).contains("editor.fixProblems"))

        // With no list showing: every open file's.
        XCTAssertTrue(editor.perform("editor.fixProblems"))
        XCTAssertEqual(asked.count, 1)
        XCTAssertEqual(
            asked[0].text,
            """
            Problems the editor shows — 2 errors in 2 open files:

            infra/main.tf:2:3: error: Unsupported argument: token=•••••• (terraform)

            main.swift:2:7: error: cannot find 'b' in scope (sourcekit)
            """)
        XCTAssertEqual(asked[0].subject, "2 errors in 2 open files")
        XCTAssertEqual(asked[0].message, "Fix these problems.")
        XCTAssertTrue(asked[0].showsBrief)
        XCTAssertEqual(asked[0].folder, folder)
        XCTAssertFalse(asked[0].text.contains(folder.path), "paths are the checkout's, never whole")

        // With the list showing: the rows it shows, and the list put away.
        editor.showProblems(.openFiles)
        editor.picker?.setQuery("scope")
        editor.problemsList?.footer?.ask.performClick(nil)
        XCTAssertNil(editor.picker)
        XCTAssertEqual(asked.count, 2)
        XCTAssertEqual(asked[1].text, "Problems the editor shows — 1 error in 1 open file:\n\nmain.swift:2:7: error: cannot find 'b' in scope (sourcekit)")
        XCTAssertEqual(asked[1].message, "Fix this problem.")

        // Without a window to ask, the button isn't offered.
        editor.onAskAgent = nil
        editor.showProblems(.openFiles)
        XCTAssertEqual(editor.problemsList?.footer?.ask.isHidden, true)
        XCTAssertFalse(editor.paletteCommands.map(\.id).contains("editor.fixProblems"))
    }

    func testTheCommandsAreInTheShortcutsList() throws {
        let list = try XCTUnwrap(KeyCommands.byID["editor.problems"])
        XCTAssertEqual(list.title, "Problems in Open Files")
        XCTAssertTrue(list.editor)
        let fix = try XCTUnwrap(KeyCommands.byID["editor.fixProblems"])
        XCTAssertEqual(fix.title, "Ask an Agent to Fix Problems…")
        XCTAssertNil(fix.defaultKey, "bindable, no key of its own")
    }
}
