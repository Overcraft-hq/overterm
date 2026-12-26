import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDatabase
@testable import OvertermDocker
@testable import OvertermKubernetes
@testable import OvertermTerraform
@testable import OvertermShell
@testable import OvertermOvergit
@testable import OvertermAPI
@testable import OvertermNotes
@testable import OvertermSimulator
@testable import OvertermUsage
@testable import OvertermSettingsPage
@testable import OvertermAgents
@testable import OvertermActivity
@testable import OvertermE2E

/// Issue #31's third patch, the editor beside an agent: the Edit menu's
/// Undo, Redo and Cut (EDIT-U3), the tree's git marks and following the
/// editor (EDIT-G6, EDIT-U2), Go to File's query (EDIT-G1) and ⌘L's text
/// from the editor (EDIT-N1); then issue P03's remainder — the disk
/// bar's Compare and a problem's hover's Ask an Agent.
@MainActor
final class EditorBesideTests: XCTestCase {
    // MARK: EDIT-U3

    func testUndoRedoAndCutAreEditMenuCommandsOnTheirKeys() {
        // MainMenu.build() sets NSApp.windowsMenu.
        _ = NSApplication.shared
        let edit = MainMenu.build().items.first { $0.submenu?.title == "Edit" }?.submenu
        func item(_ id: String) -> NSMenuItem? { edit?.items.first { $0.identifier?.rawValue == id } }
        XCTAssertEqual(item("edit.undo")?.action, Selector(("undo:")))
        XCTAssertEqual(item("edit.redo")?.action, Selector(("redo:")))
        XCTAssertEqual(item("edit.cut")?.action, #selector(NSText.cut(_:)))
        XCTAssertEqual(KeyCommands.byID["edit.undo"]?.defaultKey, "cmd+z")
        XCTAssertEqual(KeyCommands.byID["edit.redo"]?.defaultKey, "shift+cmd+z")
        XCTAssertEqual(KeyCommands.byID["edit.cut"]?.defaultKey, "cmd+x")
        // Nil target: whatever has the keyboard answers — the terminal has no say.
        XCTAssertNil(item("edit.undo")?.target)
    }

    /// The terminal keeps Ghostty's own ⌘Z and ⇧⌘Z: no unbind is written
    /// for them, whether or not Ghostty reports its key.
    func testTheTerminalKeepsGhosttysUndoKeys() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        for reported in [false, true] {
            let keys = Keybindings(
                url: dir.appendingPathComponent("keybindings.json"),
                ghosttyDefault: { action in
                    guard reported else { return nil }
                    return ["undo": KeyCombo("cmd+z"), "redo": KeyCombo("shift+cmd+z")][action] ?? nil
                }, watch: false)
            XCTAssertFalse(keys.ghosttyLines.contains("keybind = super+z=unbind"), "\(keys.ghosttyLines)")
            XCTAssertFalse(keys.ghosttyLines.contains("keybind = shift+super+z=unbind"), "\(keys.ghosttyLines)")
        }
    }

    // MARK: EDIT-G1

    func testGoToFileIsTheEditorsCmdP() {
        let command = KeyCommands.byID["editor.goToFile"]
        XCTAssertEqual(command?.defaultKey, "cmd+p")
        XCTAssertEqual(command?.editor, true)
        XCTAssertEqual(KeyCommands.all.filter { $0.defaultKey == "cmd+p" && !$0.browser }.map(\.id), ["editor.goToFile"], "the browser's Print is its own scope")
        XCTAssertEqual(KeyCommands.byID["view.presentation"]?.defaultKey, "shift+ctrl+cmd+p")
    }

    func testGoToFileQueryReadsNameLineAndColumn() {
        XCTAssertEqual(GoToFileQuery("main.swift"), GoToFileQuery(name: "main.swift"))
        XCTAssertEqual(GoToFileQuery("main.swift:12"), GoToFileQuery(name: "main.swift", line: 12))
        XCTAssertEqual(GoToFileQuery(" main.swift:12:4 "), GoToFileQuery(name: "main.swift", line: 12, column: 4))
        XCTAssertEqual(GoToFileQuery("main.swift:"), GoToFileQuery(name: "main.swift"))
        XCTAssertEqual(GoToFileQuery("main.swift:0"), GoToFileQuery(name: "main.swift", line: 1))
        XCTAssertEqual(GoToFileQuery("a:b.txt"), GoToFileQuery(name: "a:b.txt"))
        XCTAssertEqual(GoToFileQuery(""), GoToFileQuery(name: ""))
    }

    func testGoToFileRanksByNameAndListsFilesWithNoQuery() {
        let files = ["README.md", "Sources/App/main.swift", "Sources/App/Model.swift", "Tests/mainTests.swift"]
        XCTAssertEqual(GoToFileQuery("main.swift:3").ranked(files).first, "Sources/App/main.swift")
        XCTAssertEqual(GoToFileQuery("").ranked(files, limit: 2), ["README.md", "Sources/App/main.swift"])
        XCTAssertEqual(GoToFileQuery("zzz").ranked(files), [])
    }

    // MARK: EDIT-G6

    private let root = URL(fileURLWithPath: "/tmp/checkout")

    private func change(_ path: String, _ kind: ChangedFile.Kind) -> ChangedFile {
        ChangedFile(path: path, originalPath: nil, kind: kind, isStaged: false, hasUnstaged: true)
    }

    func testMarksTintFilesAndDotTheirFolders() {
        let marks = FileTreeMarks(
            root: root,
            changed: [
                change("Sources/App/main.swift", .modified), change("Sources/App/New.swift", .untracked),
                change("Sources/Lib/merge.swift", .conflicted), change("docs/gone.md", .deleted), change("added.txt", .added),
                change("Sources/App/Renamed.swift", .renamed),
            ])
        func mark(_ path: String, folder: Bool = false) -> FileMark? {
            marks.mark(for: root.appendingPathComponent(path), isDirectory: folder)
        }
        XCTAssertEqual(mark("Sources/App/main.swift"), .modified)
        XCTAssertEqual(mark("Sources/App/New.swift"), .untracked)
        XCTAssertEqual(mark("Sources/App/Renamed.swift"), .modified)
        XCTAssertEqual(mark("added.txt"), .added)
        XCTAssertNil(mark("docs/gone.md"), "a deleted file has no row")
        XCTAssertNil(mark("Sources/App/untouched.swift"))
        // A folder: the worst under it.
        XCTAssertEqual(mark("Sources", folder: true), .conflicted)
        XCTAssertEqual(mark("Sources/App", folder: true), .modified)
        XCTAssertEqual(mark("docs", folder: true), .modified, "a deletion marks its folder")
        XCTAssertNil(mark("Tests", folder: true))
        // Outside the checkout, nothing.
        XCTAssertNil(marks.mark(for: URL(fileURLWithPath: "/tmp/other/added.txt"), isDirectory: false))
    }

    func testMarksMatchTmpAndPrivateTmpAlike() {
        let marks = FileTreeMarks(root: URL(fileURLWithPath: "/private/tmp/checkout"), changed: [change("a.swift", .modified)])
        XCTAssertEqual(marks.mark(for: URL(fileURLWithPath: "/tmp/checkout/a.swift"), isDirectory: false), .modified)
        XCTAssertEqual(FileTreeMarks.relative("/private/var/x/a", to: "/var/x"), "a")
        XCTAssertNil(FileTreeMarks.relative("/var/xy/a", to: "/var/x"))
    }

    func testChangedOnlyRowsAreTheChangedFilesUnderTheirFolders() {
        let marks = FileTreeMarks(
            root: root,
            changed: [
                change("b.txt", .modified), change("Sources/App/main.swift", .modified), change("Sources/App/A.swift", .added),
                change("gone/old.md", .deleted),
            ])
        let rows = marks.changedRows().map { "\(String(repeating: " ", count: $0.depth))\($0.path)\($0.isDirectory ? "/" : "")" }
        XCTAssertEqual(rows, ["Sources/", " Sources/App/", "  Sources/App/A.swift", "  Sources/App/main.swift", "b.txt"])
    }

    func testTheTreeTakesOnlyItsOwnCheckoutsChanges() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-marks-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir.appendingPathComponent("src"), withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        FileManager.default.createFile(atPath: dir.appendingPathComponent("src/a.swift").path, contents: Data())
        let tree = FileTreeModel()
        tree.setRoot(dir)
        tree.setChanges([change("src/a.swift", .modified)], root: dir.deletingLastPathComponent())
        XCTAssertTrue(tree.marks.isEmpty, "another checkout's paths mean nothing here")
        tree.setChanges([change("src/a.swift", .modified)], root: dir)
        XCTAssertEqual(tree.marks.mark(for: dir.appendingPathComponent("src/a.swift"), isDirectory: false), .modified)
        tree.changedOnly = true
        XCTAssertEqual(tree.visibleRows.map(\.entry.name), ["src", "a.swift"])
        tree.changedOnly = false
        XCTAssertEqual(tree.visibleRows.map(\.entry.name), ["src"])
    }

    // MARK: EDIT-U2

    func testRevealOpensTheFoldersDownToTheFileAndSelectsIt() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-reveal-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir.appendingPathComponent("a/b/c"), withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        FileManager.default.createFile(atPath: dir.appendingPathComponent("a/b/c/deep.txt").path, contents: Data())
        FileManager.default.createFile(atPath: dir.appendingPathComponent("top.txt").path, contents: Data())
        let tree = FileTreeModel()
        tree.setRoot(dir)
        XCTAssertEqual(tree.rows.map(\.entry.name), ["a", "top.txt"])
        XCTAssertTrue(tree.reveal(dir.appendingPathComponent("a/b/c/deep.txt")))
        XCTAssertEqual(tree.rows.map(\.entry.name), ["a", "b", "c", "deep.txt", "top.txt"])
        XCTAssertEqual(tree.selectedRow?.entry.name, "deep.txt")
        // Outside the root, and the root itself: nothing to reveal.
        XCTAssertFalse(tree.reveal(URL(fileURLWithPath: "/usr/bin/true")))
        XCTAssertFalse(tree.reveal(dir))
        XCTAssertFalse(tree.reveal(URL(fileURLWithPath: "/")))
        XCTAssertEqual(tree.selectedRow?.entry.name, "deep.txt")
    }

    // MARK: EDIT-N1

    func testTheEditorsAskCarriesPathLinesTextAndProblem() {
        let text = EditorAskSelection.text(
            path: "Sources/main.swift", first: 12, last: 14, selection: "let a = 1\nlet b = a\nprint(b)", language: "swift",
            problem: .init(severity: "error", message: "cannot find 'c' in scope", source: "sourcekit"), scrub: false)
        XCTAssertEqual(
            text,
            "Sources/main.swift, lines 12–14:\n```swift\nlet a = 1\nlet b = a\nprint(b)\n```\n\nProblem marked there (error, sourcekit): cannot find 'c' in scope")
        XCTAssertEqual(EditorAskSelection.subject(path: "a.swift", first: 3, last: 3), "a.swift:3")
        XCTAssertEqual(EditorAskSelection.span(first: 3, last: 3), "line 3")
    }

    func testAFenceOutlastsTheBackticksInside() {
        XCTAssertEqual(EditorAskSelection.fenced("a ``` b", info: "md"), "````md\na ``` b\n````")
    }

    func testAVirtualBufferAndTfvarsAreScrubbed() {
        XCTAssertTrue(EditorAskSelection.scrubs(fileName: "prod.tfvars", isVirtual: false))
        XCTAssertTrue(EditorAskSelection.scrubs(fileName: "prod.tfvars.json", isVirtual: false))
        XCTAssertTrue(EditorAskSelection.scrubs(fileName: "deployment.yaml", isVirtual: true))
        XCTAssertFalse(EditorAskSelection.scrubs(fileName: "main.tf", isVirtual: false))
        let secret = "db_password = \"hunter2-very-secret\"\nurl = \"postgres://app:s3cretpass@db:5432/app\""
        let scrubbed = EditorAskSelection.text(path: "prod.tfvars", first: 1, last: 2, selection: secret, language: "hcl", problem: nil, scrub: true)
        XCTAssertFalse(scrubbed.contains("hunter2-very-secret"), scrubbed)
        XCTAssertFalse(scrubbed.contains("s3cretpass"), scrubbed)
        XCTAssertTrue(scrubbed.contains("db_password"), scrubbed)
        let plain = EditorAskSelection.text(path: "main.tf", first: 1, last: 2, selection: secret, language: "hcl", problem: nil, scrub: false)
        XCTAssertTrue(plain.contains("hunter2-very-secret"))
    }

    // MARK: Issue P03's remainder: Compare, and a problem's Ask

    func testCompareIsTheDisksVersionAgainstYoursAsAUnifiedDiff() {
        let diff = EditorViewController.diskComparison(
            name: "main.swift", disk: "let one = 1000\nlet two = 2\n", mine: "let one = 10\nlet two = 2\n// mine\n")
        XCTAssertEqual(
            diff,
            "--- main.swift (on disk)\n+++ main.swift (yours)\n@@ -1,2 +1,3 @@\n-let one = 1000\n+let one = 10\n let two = 2\n+// mine\n")
        XCTAssertEqual(
            EditorViewController.diskComparison(name: "a.txt", disk: "same\n", mine: "same\n"),
            "No differences: “a.txt” on disk has the same text as yours.\n")
        // A last newline alone is a difference, marked as diff marks it.
        XCTAssertEqual(
            EditorViewController.diskComparison(name: "a.txt", disk: "same", mine: "same\n"),
            "--- a.txt (on disk)\n+++ a.txt (yours)\n@@ -1,1 +1,1 @@\n-same\n\\ No newline at end of file\n+same\n")
        XCTAssertEqual(
            EditorViewController.diskComparison(name: "a.txt", disk: "old\n", mine: "new"),
            "--- a.txt (on disk)\n+++ a.txt (yours)\n@@ -1,1 +1,1 @@\n-old\n+new\n\\ No newline at end of file\n")
        XCTAssertEqual(
            EditorViewController.diskComparison(name: "a.txt", disk: "a\nend", mine: "b\nend"),
            "--- a.txt (on disk)\n+++ a.txt (yours)\n@@ -1,2 +1,2 @@\n-a\n+b\n end\n\\ No newline at end of file\n",
            "unterminated on both sides: one marker, after the context line")
        // A CRLF file ends in a newline too: no marker.
        XCTAssertEqual(
            EditorViewController.diskComparison(name: "a.txt", disk: "x\r\nold\r\n", mine: "x\r\nnew\r\n"),
            "--- a.txt (on disk)\n+++ a.txt (yours)\n@@ -1,2 +1,2 @@\n x\r\n-old\r\n+new\r\n")
        // An empty side is placed at line 0.
        XCTAssertEqual(
            EditorViewController.diskComparison(name: "a.txt", disk: "", mine: "x\n"),
            "--- a.txt (on disk)\n+++ a.txt (yours)\n@@ -0,0 +1,1 @@\n+x\n")
    }

    func testTheBarOffersCompareReloadAndKeepMine() throws {
        let editor = EditorViewController(
            theme: ChromeTheme(background: .black, foreground: .white), background: .black, foreground: .white, opener: ExternalOpener())
        _ = editor.view
        let titles = Self.buttons(in: editor.diskBar).filter { !$0.isHidden }.map(\.title)
        XCTAssertEqual(titles, ["Compare", "Reload", "Keep Mine"])
        editor.diskBar.isHidden = false
        var pressed: [String] = []
        editor.diskBar.onCompare = { pressed.append("compare") }
        Self.buttons(in: editor.diskBar).first?.performClick(nil)
        XCTAssertEqual(pressed, ["compare"])
    }

    func testCompareOpensADiffBesideTheFileAndLeavesItAlone() async throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-compare-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let url = folder.appendingPathComponent("main.swift")
        try "let one = 1\n".write(to: url, atomically: true, encoding: .utf8)
        let editor = EditorViewController(
            theme: ChromeTheme(background: .black, foreground: .white), background: .black, foreground: .white, opener: ExternalOpener())
        _ = editor.view
        let opened = await withCheckedContinuation { done in editor.open(url) { done.resume(returning: $0) } }
        XCTAssertTrue(opened)
        let file = try XCTUnwrap(editor.active)
        file.storage.replaceCharacters(in: NSRange(location: file.storage.length, length: 0), with: "// mine\n")
        try "let one = 2\n".write(to: url, atomically: true, encoding: .utf8)

        editor.compareWithDisk(file)
        let diff = try XCTUnwrap(editor.active)
        XCTAssertFalse(diff === file)
        XCTAssertEqual(diff.name, "main.swift (disk vs yours).diff")
        XCTAssertTrue(diff.isReadOnly)
        XCTAssertNotNil(diff.document.unsaveable, "nothing to save")
        XCTAssertEqual(diff.storage.string, "--- main.swift (on disk)\n+++ main.swift (yours)\n@@ -1,1 +1,2 @@\n-let one = 2\n+let one = 1\n+// mine\n")
        XCTAssertEqual(file.storage.string, "let one = 1\n// mine\n", "the file keeps your text")
        XCTAssertEqual(try String(contentsOf: url, encoding: .utf8), "let one = 2\n", "and the disk its own")
    }

    /// Save As… onto a file another tab has open is refused, both files
    /// left as they were; onto a new one the tab follows it.
    func testSaveAsNeverWritesAFileAnotherTabHas() async throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-saveas-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let a = folder.appendingPathComponent("a.txt")
        let b = folder.appendingPathComponent("b.txt")
        try "a\n".write(to: a, atomically: true, encoding: .utf8)
        try "b\n".write(to: b, atomically: true, encoding: .utf8)
        let editor = EditorViewController(
            theme: ChromeTheme(background: .black, foreground: .white), background: .black, foreground: .white, opener: ExternalOpener())
        _ = editor.view
        _ = await withCheckedContinuation { done in editor.open(b) { done.resume(returning: $0) } }
        _ = await withCheckedContinuation { done in editor.open(a) { done.resume(returning: $0) } }
        let first = try XCTUnwrap(editor.active)
        XCTAssertNotNil(editor.saveAsConflict(first, to: b))
        editor.save(first, as: b)
        XCTAssertEqual(try String(contentsOf: b, encoding: .utf8), "b\n", "the other tab's file untouched")
        XCTAssertEqual(first.url?.standardizedFileURL, a.standardizedFileURL)
        let c = folder.appendingPathComponent("c.txt")
        XCTAssertNil(editor.saveAsConflict(first, to: c))
        editor.save(first, as: c)
        XCTAssertEqual(first.url?.standardizedFileURL, c.standardizedFileURL)
        XCTAssertEqual(try String(contentsOf: c, encoding: .utf8), "a\n")
    }

    func testAProblemsAskIsItsLineAndTheProblem() async throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-ask-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let url = folder.appendingPathComponent("main.swift")
        try "let a = 1\nprint(b)\nlet c = 3\n".write(to: url, atomically: true, encoding: .utf8)
        let editor = EditorViewController(
            theme: ChromeTheme(background: .black, foreground: .white), background: .black, foreground: .white, opener: ExternalOpener())
        _ = editor.view
        editor.workspaceRoot = { folder }
        let opened = await withCheckedContinuation { done in editor.open(url) { done.resume(returning: $0) } }
        XCTAssertTrue(opened)
        let at = ("let a = 1\nprint(b)\n" as NSString).range(of: "b)").location
        let worse = EditorDiagnostic(range: NSRange(location: at, length: 0), severity: .error, message: "cannot find 'b' in scope", source: "sourcekit")
        let milder = EditorDiagnostic(range: NSRange(location: 0, length: 9), severity: .warning, message: "never used", source: nil)
        editor.active?.serverDiagnostics = [milder, worse]

        let place = try XCTUnwrap(editor.askAbout(worse))
        XCTAssertEqual(place.subject, "main.swift:2")
        XCTAssertEqual(
            place.text, "main.swift, line 2:\n```swift\nprint(b)\n```\n\nProblem marked there (error, sourcekit): cannot find 'b' in scope")
        XCTAssertEqual(place.folder?.standardizedFileURL, folder.standardizedFileURL)
        // A stretch: its own text, and that problem rather than the worst there.
        let stretch = try XCTUnwrap(editor.askAbout(milder))
        XCTAssertEqual(stretch.subject, "main.swift:1")
        XCTAssertTrue(stretch.text.hasSuffix("Problem marked there (warning): never used"), stretch.text)
    }

    func testAProblemOnABlankLineCanStillBeAsked() async throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-ask-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let url = folder.appendingPathComponent("main.swift")
        try "x\n  \n".write(to: url, atomically: true, encoding: .utf8)
        let editor = EditorViewController(
            theme: ChromeTheme(background: .black, foreground: .white), background: .black, foreground: .white, opener: ExternalOpener())
        _ = editor.view
        editor.workspaceRoot = { folder }
        let opened = await withCheckedContinuation { done in editor.open(url) { done.resume(returning: $0) } }
        XCTAssertTrue(opened)
        let spaces = EditorDiagnostic(range: NSRange(location: 2, length: 2), severity: .warning, message: "trailing whitespace", source: nil)
        XCTAssertEqual(try XCTUnwrap(editor.askAbout(spaces)).subject, "main.swift:2")
        // A place at the very end: the empty last line.
        let end = EditorDiagnostic(range: NSRange(location: 5, length: 0), severity: .error, message: "expected expression", source: nil)
        let asked = try XCTUnwrap(editor.askAbout(end))
        XCTAssertEqual(asked.subject, "main.swift:3")
        XCTAssertTrue(asked.text.hasSuffix("Problem marked there (error): expected expression"), asked.text)
        // A selection of blanks alone is still nothing to ask about.
        editor.textView.setSelectedRange(NSRange(location: 2, length: 2))
        XCTAssertNil(editor.askAboutSelection())
    }

    func testTheHoverIsPutAwayWhenTheTextUnderItChanges() async throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-hover-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let url = folder.appendingPathComponent("main.swift")
        try "let a = 1\n".write(to: url, atomically: true, encoding: .utf8)
        let editor = EditorViewController(
            theme: ChromeTheme(background: .black, foreground: .white), background: .black, foreground: .white, opener: ExternalOpener())
        _ = editor.view
        let opened = await withCheckedContinuation { done in editor.open(url) { done.resume(returning: $0) } }
        XCTAssertTrue(opened)
        let buffer = try XCTUnwrap(editor.active)

        // An edit, as typing makes one.
        editor.hover = NSPopover()
        buffer.storage.replaceCharacters(in: NSRange(location: 0, length: 0), with: "// typed\n")
        XCTAssertNil(editor.hover, "an edit")
        // The whole text replaced from outside: a shared buffer followed.
        editor.hover = NSPopover()
        EditorViewController.replaceWhole(buffer, with: "let b = 2\n")
        XCTAssertNil(editor.hover, "a shared buffer's update")
        // The disk's version taken.
        try "let c = 3\n".write(to: url, atomically: true, encoding: .utf8)
        editor.hover = NSPopover()
        editor.reloadFromDisk(buffer)
        XCTAssertNil(editor.hover, "a reload")
        XCTAssertEqual(buffer.storage.string, "let c = 3\n")
        // Colours alone are no change to the text.
        editor.hover = NSPopover()
        buffer.storage.addAttribute(.foregroundColor, value: NSColor.red, range: NSRange(location: 0, length: 3))
        XCTAssertNotNil(editor.hover, "an attribute is not an edit")
    }

    func testAProblemsHoverOffersAskOnlyWhenTheEditorCanHandItOver() throws {
        let editor = EditorViewController(
            theme: ChromeTheme(background: .black, foreground: .white), background: .black, foreground: .white, opener: ExternalOpener())
        _ = editor.view
        let problem = EditorDiagnostic(range: NSRange(location: 0, length: 1), severity: .error, message: "boom", source: nil)
        var asked = 0
        let with = EditorHover.popover(text: "", problems: [problem], theme: editor.theme, font: EditorViewController.font, ask: { asked += 1 })
        let button = try XCTUnwrap(Self.buttons(in: try XCTUnwrap(with.contentViewController?.view)).first)
        XCTAssertEqual(button.title, EditorHover.askTitle)
        XCTAssertEqual(button.accessibilityIdentifier(), "editor.hover.ask")
        button.performClick(nil)
        XCTAssertEqual(asked, 1)
        let without = EditorHover.popover(text: "", problems: [problem], theme: editor.theme, font: EditorViewController.font)
        XCTAssertTrue(Self.buttons(in: try XCTUnwrap(without.contentViewController?.view)).isEmpty)
    }

    /// A window that is key whatever the Mac's focus: a popover opened in one is given the keyboard.
    private final class KeyWindow: NSWindow {
        override var isKeyWindow: Bool { true }
        override var canBecomeKey: Bool { true }
    }

    func testAHoverLeavesTheKeyboardInTheText() throws {
        _ = NSApplication.shared
        let editor = EditorViewController(
            theme: ChromeTheme(background: .black, foreground: .white), background: .black, foreground: .white, opener: ExternalOpener())
        let window = KeyWindow(contentRect: NSRect(x: 0, y: 0, width: 500, height: 300), styleMask: [.titled], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.alphaValue = 0
        window.contentView = editor.view
        window.orderBack(nil)
        defer { window.close() }
        editor.focus()
        XCTAssertTrue(window.firstResponder === editor.textView)
        editor.tell("No table's name at the caret.", at: 0)
        defer { editor.closeHover() }
        XCTAssertEqual(editor.hover?.isShown, true, "given the keyboard back, it stays up")
        XCTAssertTrue(window.firstResponder === editor.textView, "\(String(describing: window.firstResponder))")
    }

    private static func buttons(in view: NSView) -> [NSButton] {
        (view as? NSButton).map { [$0] } ?? view.subviews.flatMap { buttons(in: $0) }
    }
}
